//! The AI task window over files (`docs/ai-library-plan.md` 5.6): what it takes, what it sends,
//! where it writes, and the undo of a rewrite.

use super::ai_tests::{engine, wait};
use super::files_tests::{app, open_now, scratch};
use super::task::{added_wait, changed_since_sent, stopped_ahead};
use super::*;
use crate::ai::Panel;
use crate::keys::KeyName;
use crate::task_ui::{DestChoice, FileKind, Focus, Hit, TaskKind};
use mdedit_core::ai::Connection;
use mdedit_core::runs;

/// Press Apply once, then let the event loop finish any deferred write and its final checkpoint.
pub(super) fn apply_file_review(a: &mut App) {
    a.ai_review_action(crate::ai::Hit::Apply);
    finish_rewrite_retries(a);
}

pub(super) fn finish_rewrite_retries(a: &mut App) {
    let mut wake = Instant::now();
    let timeout = wake + Duration::from_secs(5);
    while a.task_rewrite_retry.is_some() || !a.task_rewrite_closes.is_empty() {
        std::thread::sleep(wake.saturating_duration_since(Instant::now()));
        let now = Instant::now();
        assert!(now < timeout, "the event loop did not finish the rewrite");
        wake = a.timers(now).unwrap_or(timeout).min(timeout);
    }
}

/// A window over a scratch folder with a library beside its settings.
fn open(tag: &str, kind: TaskKind, files: Vec<PathBuf>) -> (App, PathBuf) {
    let dir = scratch(tag);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.task_open(kind, files);
    (a, dir)
}

/// The same, with the AI on and 5.5's review not opening its panes.
fn ai_open(tag: &str, kind: TaskKind, files: Vec<PathBuf>) -> (App, PathBuf) {
    engine();
    let dir = scratch(tag);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    std::fs::create_dir_all(dir.join("library")).expect("library");
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    a.docs.prefs.ai_review_preview = false;
    a.task_open(kind, files);
    (a, dir)
}

fn pasta(dir: &Path) -> PathBuf {
    let p = dir.join("pasta.md");
    std::fs::write(&p, "# Pasta\n\nBoil it.\n").expect("pasta");
    p
}

/// THE FILES on "Link them" (D-209): for the tests of what linking does; the default is to
/// copy the files in.
fn link_them(a: &mut App) {
    a.docs.prefs.ai_files = mdedit_core::prefs::FilesGo::Link;
    if let Some(s) = a.task.as_mut() {
        s.files_go = mdedit_core::prefs::FilesGo::Link;
    }
}

/// A group made and chosen, so "Add N to the library" has somewhere to go.
fn with_group(a: &mut App, name: &str) {
    if let Some(s) = a.task.as_mut() {
        s.dest = DestChoice::New(name.to_string());
        s.new_group = Some(mdshared_ui::textfield::TextField::new());
        s.new_group.as_mut().expect("field").set_text(name);
    }
    a.task_new_group_commit();
}

#[test]
fn a_window_opens_with_no_files_and_no_request() {
    let (a, _dir) = open("task-open", TaskKind::File, Vec::new());
    let s = a.task.as_ref().expect("the window is open");
    assert!(s.files.is_empty());
    assert!(s.asking.is_none());
}

#[test]
fn both_ai_off_file_demos_use_the_connections_own_label() {
    let dir = scratch("task-off-demo");
    pasta(&dir);
    for (name, kind) in [
        ("files-off", TaskKind::File),
        ("files-other-off", TaskKind::Rewrite),
    ] {
        let mut a = app();
        a.docs.prefs.ai_connection = Connection::Off;
        assert!(a.task_demo_files(name, &dir));
        let s = a.task.as_ref().expect("demo window");
        assert!(!s.ai_on, "{name}");
        assert_eq!(s.task, kind, "{name}");
        assert_eq!(s.via, a.ai_via(), "{name}");
    }
}

#[test]
fn the_edit_each_demos_mark_and_name_only_text_files() {
    // The shots' folder sorts a picture and a PDF among the text files: the demos behind
    // `task-edit-added-wait` and `task-edit-changed-since-sent` must mark done, and name, only
    // files Edit each would send.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/task-demo");
    for (name, named) in [
        ("edit-added-wait", "pasta.md"),
        ("edit-changed-since-sent", "notes.md"),
    ] {
        let mut a = app();
        assert!(a.task_demo_files(name, &dir), "{name}");
        let s = a.task.as_ref().expect("demo window");
        for f in &s.files {
            assert!(
                !f.done || f.text.is_some(),
                "{name}: {} marked done",
                f.name
            );
        }
        let notice = s.notice.clone().unwrap_or_default();
        assert!(notice.starts_with(named), "{name}: {notice}");
        let f = s.files.iter().find(|f| f.name == named).expect("named");
        assert!(!f.done, "{name}");
    }
}

#[test]
fn the_stopped_ahead_demo_names_the_file_after_the_one_in_front() {
    // The file asked for ahead is the one after the file in front: in the shots' folder, the
    // second that holds text, never the first.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/task-demo");
    let mut a = app();
    assert!(a.task_demo_files("edit-stopped-ahead", &dir));
    let s = a.task.as_ref().expect("demo window");
    assert_eq!(
        s.notice.as_deref(),
        Some(stopped_ahead("notes.md").as_str())
    );
}

/// Draws the open task window in a `w` by `h` window, as the app does.
fn draw_task(a: &mut App, w: u32, h: u32) {
    use mdshared_text::Bitmap;
    use mdshared_ui::gfx::{Gfx, Painter};
    let mut bm = Bitmap::new(w, h);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
    let s = a.task.as_mut().expect("the window");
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

#[test]
fn every_edit_each_notice_is_drawn_whole_and_the_list_ends_above_it() {
    // At the narrowest window the shots use, a notice of Edit each is wrapped to the lines its
    // words need, inside the card, and the list's rows end above it (the list scrolls): no
    // row's second line is drawn under it.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/task-demo");
    let long = "a recipe with a long name from my grandmother's kitchen.md";
    let extra = [
        added_wait(12, long, "Edit 3 files"),
        changed_since_sent(long, "Edit 3 files"),
        stopped_ahead(long),
    ];
    let mut wrapped = false;
    for (w, h) in [(520, 600), (640, 600), (800, 700), (1280, 800)] {
        for demo in [
            "edit-stopped-ahead",
            "edit-added-wait",
            "edit-changed-since-sent",
        ] {
            for k in 0..=extra.len() {
                let mut a = app();
                assert!(a.task_demo_files(demo, &dir));
                if let Some(text) = k.checked_sub(1).and_then(|k| extra.get(k)) {
                    a.task.as_mut().expect("the window").notice = Some(text.clone());
                }
                draw_task(&mut a, w, h);
                let s = a.task.as_ref().expect("the window");
                let (bar, lines) = s.foot.expect("a notice is drawn");
                let card = crate::task_ui::card(w as f32, h as f32);
                let at = format!("{demo} {k} at {w}x{h}");
                assert!(bar.x >= card.x && bar.right() <= card.right(), "{at}");
                assert!(bar.y >= card.y && bar.bottom() <= card.bottom(), "{at}");
                assert!(lines >= 1, "{at}");
                assert!(
                    bar.h >= 32.0 + (lines - 1) as f32 * 16.0,
                    "{at}: {lines} lines in {} px",
                    bar.h
                );
                assert!(
                    s.list.area.bottom() <= bar.y + 0.01,
                    "{at}: the list under it"
                );
                wrapped |= w == 520 && lines > 1;
            }
        }
    }
    assert!(wrapped, "at 520 px a long notice takes more than one line");
}

#[test]
fn a_previous_rewrite_setting_opens_edit_each() {
    assert_previous_ai_task_setting("rewrite", TaskKind::Rewrite, "Edit each");
}

#[test]
fn a_previous_notes_setting_opens_write_them_up() {
    assert_previous_ai_task_setting("notes", TaskKind::Notes, "Write them up");
}

#[test]
fn parts_is_the_fifth_task_and_is_remembered() {
    assert_eq!(TaskKind::ALL.last().copied(), Some(TaskKind::Parts));
    assert_previous_ai_task_setting("parts", TaskKind::Parts, "File its parts");
    let (mut a, _) = open("parts-remember", TaskKind::File, Vec::new());
    a.task_act(Hit::Kind(TaskKind::Parts));
    a.task_close();
    assert_eq!(a.docs.prefs.ai_task, mdedit_core::prefs::AiTask::Parts);
}

fn assert_previous_ai_task_setting(key: &str, kind: TaskKind, label: &str) {
    let dir = scratch("task-stored-kind");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let settings = dir.join("settings.ini");
    let line = format!("ai_task={key}");
    std::fs::write(&settings, format!("[preferences]\n{line}\n")).expect("settings");
    let mut a = app();
    a.docs.prefs = Session::read(&settings).expect("read settings").prefs;
    a.session_path = Some(settings);
    a.command(crate::commands::CommandId::AiTaskFiles);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.task, kind, "{line}");
    assert!(a.docs.prefs.serialize().lines().any(|l| l == line));
    assert_eq!(s.task.label(), label);
}

#[test]
fn a_previous_split_prompt_is_listed_under_cut_into_notes() {
    assert_previous_saved_prompt(
        TaskKind::Split,
        "Cut into notes",
        "Chapters",
        "One note per chapter.",
    );
}

#[test]
fn a_prompt_without_a_kind_is_listed_under_edit_each() {
    assert_previous_saved_prompt(TaskKind::Rewrite, "Edit each", "Tidy", "Keep the meaning.");
}

#[test]
fn parts_lists_only_its_saved_prompts() {
    assert_previous_saved_prompt(
        TaskKind::Parts,
        "File its parts",
        "By dish",
        "Keep shopping lists.",
    );
}

fn assert_previous_saved_prompt(kind: TaskKind, label: &str, name: &str, instruction: &str) {
    let dir = scratch("task-stored-prompts");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let prompts = "# Prompts\n\n## Chapters\n\nkind: split\n\nOne note per chapter.\n\n\
                   ## Tidy\n\nKeep the meaning.\n\n## By dish\n\nkind: parts\n\nKeep shopping lists.\n";
    std::fs::write(dir.join(mdedit_core::ai::PROMPTS_FILE), prompts).expect("saved prompts");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.ai_load_prompts();
    a.task_open(TaskKind::File, Vec::new());
    a.task_act(Hit::Kind(kind));
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.task, kind);
    assert_eq!(s.prompts.len(), 1);
    assert_eq!(s.prompts[0].name, name);
    assert_eq!(s.prompts[0].instruction, instruction);
    assert_eq!(s.task.label(), label);
}

#[test]
fn edit_each_button_names_the_action_and_counts_the_files() {
    let (mut a, dir) = open("task-edit-label", TaskKind::Rewrite, Vec::new());
    assert_eq!(a.task.as_ref().unwrap().primary_label(), "Edit");
    let paths = ["one.md", "two.md", "three.md"].map(|name| {
        let path = dir.join(name);
        std::fs::write(&path, "# Recipe\n").expect("text file");
        path
    });
    a.task_add_paths(paths.to_vec());
    assert_eq!(a.task.as_ref().unwrap().primary_label(), "Edit 3 files");
}

#[test]
fn a_file_added_is_probed_and_a_picture_is_never_read() {
    let dir = scratch("task-probe");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let picture = dir.join("lasagne.jpg");
    std::fs::write(&picture, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![text, picture]);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), 2);
    assert_eq!(s.files[0].kind, FileKind::Text);
    assert_eq!(s.files[0].heading.as_deref(), Some("Pasta"));
    assert!(s.files[0].text.is_some());
    assert_eq!(s.files[1].kind, FileKind::Picture);
    assert!(s.files[1].text.is_none());
    assert_eq!(
        s.files[1].reason_for(TaskKind::Rewrite).as_deref(),
        Some("a picture: not sent for this task")
    );
}

#[test]
fn the_filing_request_sends_names_and_digests_and_no_path() {
    let dir = scratch("task-digest");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text]);
    let s = a.task.as_ref().expect("open");
    let ids = s.taking_part();
    let prompt = crate::task_ui::filing_prompt("By dish", &ids, &s.files);
    assert!(prompt.contains("pasta.md"));
    assert!(prompt.contains("first heading: Pasta"));
    assert!(!prompt.contains(&dir.to_string_lossy().to_string()));
    assert!(prompt.contains("By dish"));
}

#[test]
fn a_new_group_is_made_in_the_library_and_chosen() {
    let (mut a, dir) = open("task-group", TaskKind::File, Vec::new());
    if let Some(s) = a.task.as_mut() {
        s.dest = DestChoice::New("Recipes".to_string());
        s.new_group = Some(mdshared_ui::textfield::TextField::new());
        s.new_group.as_mut().expect("field").set_text("Recipes");
    }
    a.task_new_group_commit();
    let s = a.task.as_ref().expect("open");
    assert!(matches!(s.dest, DestChoice::Group(_)));
    assert_eq!(s.groups.last().map(|g| g.name.as_str()), Some("Recipes"));
    assert!(dir.join("library").join("Recipes.md").is_file());
}

#[test]
fn escape_closes_the_window() {
    let (mut a, _dir) = open("task-escape", TaskKind::File, Vec::new());
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task.is_none());
}

#[test]
fn a_click_on_a_file_toggles_its_tick() {
    let dir = scratch("task-tick");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text]);
    a.compose();
    assert!(a.task.as_ref().expect("open").files[0].ticked);
    let centre = a.task.as_ref().and_then(|s| {
        s.hits
            .iter()
            .find(|(h, _)| *h == Hit::File(0))
            .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
    });
    let (x, y) = centre.expect("the row was drawn");
    a.ui.mouse = (x, y);
    a.task_press();
    a.task_release();
    assert!(!a.task.as_ref().expect("open").files[0].ticked);
}

#[test]
fn no_group_chosen_writes_nothing() {
    let dir = scratch("task-nogroup");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text]);
    with_group(&mut a, "Recipes");
    if let Some(s) = a.task.as_mut() {
        s.dest = DestChoice::Decide;
        s.planned = true;
        s.files[0].title = Some("Pasta".to_string());
    }
    a.task_file_write();
    let body = std::fs::read_to_string(dir.join("library").join("Recipes.md")).expect("group");
    assert!(!body.contains("[Pasta]"), "{body}");
    assert!(a.task.is_some(), "the window stays");
}

#[test]
fn file_them_with_the_ai_off_plans_then_writes_the_link() {
    let dir = scratch("task-off");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let pdf = dir.join("menu.pdf");
    std::fs::write(&pdf, "%PDF-1.4\n").expect("pdf");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text.clone(), pdf.clone()]);
    with_group(&mut a, "Recipes");
    link_them(&mut a);
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert!(s.planned, "the plan is made without a request");
    assert!(s.asking.is_none());
    a.task_file_write();
    assert!(a.task.is_none(), "the window closes when the links are in");
    let group = dir.join("library").join("Recipes.md");
    let body = std::fs::read_to_string(&group).expect("the group file");
    assert!(body.contains("[Pasta]"), "{body}");
    assert!(body.contains("[menu]"), "the PDF is linked by name: {body}");
    let lib = mdshared_app::library::parse(&body, &dir.join("library"));
    assert_eq!(lib.entries.len(), 2);
    assert!(
        lib.entries
            .iter()
            .any(|e| crate::library_pane::same_note(&e.path, &text))
    );
    assert!(
        lib.entries
            .iter()
            .any(|e| crate::library_pane::same_note(&e.path, &pdf))
    );
}

#[test]
fn file_them_sends_digests_and_writes_what_the_model_placed_and_never_a_picture() {
    let dir = scratch("task-file-ai");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let picture = dir.join("lasagne.jpg");
    std::fs::write(&picture, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text.clone(), picture.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    with_group(&mut a, "Recipes");
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("TASKFILE: by dish");
        s.files[1].ticked = true;
    }
    // A picture is never a library entry of its own (D-204): ticked or not, it takes no part,
    // so nothing of it is sent.
    let sent = a.task_request_text().unwrap_or_default();
    assert!(sent.contains("Pasta"), "{sent}");
    assert!(!sent.contains("lasagne"), "the picture is not sent: {sent}");
    link_them(&mut a);
    a.task_run();
    wait(&mut a, |a| a.task.as_ref().is_some_and(|s| s.planned));
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files[0].title.as_deref(), Some("Pasta"));
    assert_eq!(s.files[0].sections, ["Food", "Dinner"]);
    assert_eq!(
        s.files[1].reason_for(TaskKind::File).as_deref(),
        Some(crate::task_ui::PICTURE_NOT_FILED)
    );
    a.task_file_write();
    let group = dir.join("library").join("Recipes.md");
    let body = std::fs::read_to_string(&group).expect("the group file");
    assert!(body.contains("## Food"), "{body}");
    assert!(body.contains("### Dinner"), "{body}");
    assert!(body.contains("[Pasta]"), "{body}");
    assert!(
        !body.contains("lasagne"),
        "the picture is not filed: {body}"
    );
    let lib = mdshared_app::library::parse(&body, &dir.join("library"));
    assert_eq!(lib.entries.len(), 1, "{body}");
    assert!(crate::library_pane::same_note(&lib.entries[0].path, &text));
}

#[test]
fn a_forty_first_file_waits_for_a_second_request() {
    let dir = scratch("task-batch");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let mut files = Vec::new();
    for i in 0..41 {
        let p = dir.join(format!("note-{i}.md"));
        std::fs::write(&p, format!("# Note {i}\n")).expect("note");
        files.push(p);
    }
    let (mut a, _dir) = ai_open("task-batch-ai", TaskKind::File, files);
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text("TASKFILE: by number");
    }
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.asking.as_ref().expect("out").batch.len(), 40);
    assert_eq!(s.batch_queue.len(), 2, "the 41st is in a second request");
}

#[test]
fn unticked_files_are_not_sent() {
    let (mut a, dir) = ai_open("task-tick-send", TaskKind::File, Vec::new());
    let first = pasta(&dir);
    let extra = dir.join("extra.md");
    std::fs::write(&extra, "# Extra\n").expect("extra");
    a.task_add_paths(vec![first, extra]);
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text("TASKFILE: by dish");
        s.files[1].ticked = false;
    }
    a.task_run();
    let s = a.task.as_ref().expect("open");
    let batch = &s.asking.as_ref().expect("out").batch;
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0], 0);
}

#[test]
fn a_rewrite_is_reviewed_then_written_in_place_with_its_original_in_the_record() {
    let dir = scratch("task-rewrite");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![text.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy it");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    assert_eq!(
        std::fs::read_to_string(&text).expect("unchanged"),
        "# Pasta\n\nBoil it.\n",
        "nothing is written before Apply"
    );
    let Some(Panel::Review(rv)) = &a.ai.panel else {
        panic!("a review");
    };
    assert!(rv.file.is_some(), "it is a review of a file");
    assert!(!rv.hunks.is_empty(), "the changes are listed");
    assert_eq!(rv.spec.title, "Edit pasta.md");
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&text).expect("written"), "# Done\n");
    assert!(a.ai.panel.is_none(), "the review is closed");
    assert!(a.task.is_none(), "the run is over");
    let root = dir.join("library");
    let runs = runs::list(&root);
    assert_eq!(runs.len(), 1, "the run's record");
    assert_eq!(runs[0].record.kind, runs::Kind::Rewrite);
    assert_eq!(runs[0].record.originals.len(), 1);
    assert_eq!(runs[0].record.originals[0].text, "# Pasta\n\nBoil it.\n");
}

#[test]
fn gap_a_busy_rewrite_schedules_a_retry_and_keeps_it_across_hover() {
    let (mut a, dir) = ai_open("task-retry-apply", TaskKind::Rewrite, Vec::new());
    let file = pasta(&dir);
    a.task_add_paths(vec![file.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    let library = dir.join("library");
    let (path, record) = runs::start_rewrite(&library, "Tidy it", None, &file).unwrap();
    let lock = library
        .join(".run-locks")
        .join(path.file_name().unwrap())
        .with_extension("lock");
    let lock = std::fs::File::options()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    lock.lock().unwrap();
    a.task_record = Some((path, record));
    let before = std::fs::read(&file).unwrap();

    a.ai_review_action(crate::ai::Hit::Apply);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(a.task_rewrite_retry.is_some(), "an event loop retry");
    assert!(a.ai.review().expect("open review").blocked.is_none());
    a.compose();
    let button =
        a.ai.hits
            .iter()
            .find(|(h, _)| *h == crate::ai::Hit::Apply)
            .unwrap()
            .1;
    a.ai_pointer(button.cx(), button.cy());
    assert_eq!(a.ai.hover, Some(crate::ai::Hit::Apply));
    lock.unlock().unwrap();
    finish_rewrite_retries(&mut a);
    assert!(a.task_rewrite_retry.is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Done\n");
}

fn queued_final_checkpoint(tag: &str) -> (App, PathBuf, PathBuf) {
    let dir = scratch(tag);
    let library = dir.join("library");
    let file = pasta(&dir);
    let (path, mut record) = runs::start_rewrite(&library, "Tidy it", None, &file).unwrap();
    runs::rewrite_into(
        &path,
        &mut record,
        &library,
        &runs::RewriteFile {
            path: file.clone(),
            before: std::fs::read_to_string(&file).unwrap(),
            after: "# Done\n".into(),
            bom: false,
        },
    )
    .unwrap();
    let lock = library
        .join(".run-locks")
        .join(path.file_name().unwrap())
        .with_extension("lock");
    let lock = std::fs::File::options()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    lock.lock().unwrap();
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_record = Some((path.clone(), record));
    a.task_rewrite_finish();
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Writing
    );
    lock.unlock().unwrap();
    (a, path, library)
}

#[test]
fn the_event_loop_retries_a_busy_final_checkpoint_to_done() {
    let (mut a, path, library) = queued_final_checkpoint("task-final-retry");
    finish_rewrite_retries(&mut a);
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Done
    );
}

#[test]
fn closing_the_editor_drains_its_queued_final_checkpoint() {
    let (mut a, path, library) = queued_final_checkpoint("task-final-close-window");
    a.on_window_event(WindowEvent::CloseRequested);
    assert!(a.exit);
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Done
    );
}

#[test]
fn apply_starts_a_new_record_when_only_its_new_totals_would_overflow() {
    let (mut a, dir) = ai_open("task-rewrite-sent-size", TaskKind::Rewrite, Vec::new());
    let library = dir.join("library");
    let filler = dir.join("earlier.md");
    let before = "x".repeat(super::notes_write::RECORD_MAX - 4096);
    std::fs::write(&filler, &before).unwrap();
    let (path, mut record) = runs::start_rewrite(&library, "Tidy it", None, &filler).unwrap();
    runs::rewrite_into(
        &path,
        &mut record,
        &library,
        &runs::RewriteFile {
            path: filler,
            before,
            after: "# Earlier\n".into(),
            bom: false,
        },
    )
    .unwrap();
    let file = pasta(&dir);
    assert!(runs::rewrite_fits(
        &record,
        &library,
        &runs::RewriteFile {
            path: file.clone(),
            before: std::fs::read_to_string(&file).unwrap(),
            after: "# Done\n".into(),
            bom: false,
        }
    ));
    a.task_add_paths(vec![file.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    a.task_record = Some((path.clone(), record));
    a.task_sent.connection = "claude-api".into();
    a.task_sent.model = "M".repeat(4096);
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "# Done\n");
    let records = runs::list(&library);
    assert_eq!(records.len(), 2);
    assert!(
        records
            .iter()
            .all(|r| r.record.state == runs::State::Done && r.record.originals.len() == 1)
    );
    assert!(records.iter().any(|r| {
        r.path != path
            && r.record
                .sent
                .as_ref()
                .is_some_and(|s| s.model.len() == 4096)
    }));
}

#[test]
fn a_rewrite_checkpoint_warning_is_visible_even_if_the_run_finishes() {
    let (mut a, dir) = ai_open("task-checkpoint-warning", TaskKind::Rewrite, Vec::new());
    let file = pasta(&dir);
    a.task_add_paths(vec![file.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    super::task::CHECKPOINT_REFUSAL.set(Some("checkpoint unavailable"));
    apply_file_review(&mut a);
    assert!(a.task.is_none());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "# Done\n");
    assert!(said(&a).contains("checkpoint unavailable"));
}

struct NoGate;
impl runs::Gate for NoGate {
    fn add_links(&mut self, _file: &Path, _links: &[runs::Link]) -> Result<(), String> {
        Ok(())
    }
    fn remove_links(
        &mut self,
        _file: &Path,
        _links: &[runs::LinkRemoval],
        _headings: &[Vec<String>],
    ) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn undo_of_a_rewrites_record_puts_the_original_back() {
    let dir = scratch("task-undo");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![text.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy it");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&text).expect("written"), "# Done\n");
    let root = dir.join("library");
    let run = runs::list(&root).remove(0);
    let report = runs::undo(&run.path, &run.record, &root, &mut NoGate);
    assert!(report.refusal.is_none(), "{:?}", report.refusal);
    assert_eq!(report.restored.len(), 1);
    assert_eq!(
        std::fs::read_to_string(&text).expect("back"),
        "# Pasta\n\nBoil it.\n"
    );
}

#[test]
fn a_file_changed_since_the_answer_is_not_written_and_says_so() {
    let dir = scratch("task-changed");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![text.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy it");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    std::fs::write(&text, "# Pasta\n\nSomeone else edited this.\n").expect("edit");
    a.task_review_apply();
    let Some(Panel::Review(rv)) = &a.ai.panel else {
        panic!("the review stays");
    };
    assert!(rv.blocked.is_some(), "it says why it cannot write");
    assert_eq!(
        std::fs::read_to_string(&text).expect("unchanged"),
        "# Pasta\n\nSomeone else edited this.\n"
    );
    assert!(runs::list(&dir.join("library")).is_empty());
}

/// The second file is asked for ahead while the first is reviewed (D-326, in place of D-142's
/// one request at a time), and written only after its own review.
#[test]
fn the_second_file_waits_for_the_first_files_review() {
    let dir = scratch("task-two");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let one = pasta(&dir);
    let two = dir.join("bread.md");
    std::fs::write(&two, "# Bread\n\nBake it.\n").expect("bread");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![one.clone(), two.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy them");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    assert_eq!(
        a.task_sent.requests, 2,
        "the first file, and the second asked ahead"
    );
    assert_eq!(
        std::fs::read_to_string(&two).expect("bread"),
        "# Bread\n\nBake it.\n",
        "the second file is untouched"
    );
    apply_file_review(&mut a);
    wait(&mut a, |a| a.ai.panel.is_some());
    assert_eq!(a.task_sent.requests, 2);
    apply_file_review(&mut a);
    assert!(a.task.is_none());
    let runs = runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1, "one run, two files");
    assert_eq!(runs[0].record.originals.len(), 2);
}

#[test]
fn split_them_opens_a_plan_on_the_file_and_no_tab() {
    let dir = scratch("task-split");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = dir.join("trip.md");
    std::fs::write(&text, "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n").expect("trip");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    let tabs = a.docs.tabs.len();
    a.task_open(TaskKind::Split, vec![text]);
    with_group(&mut a, "Trips");
    a.task_run();
    assert!(a.plan.is_some(), "the plan screen is open");
    assert!(a.task.is_none(), "the window waits behind it");
    assert_eq!(a.docs.tabs.len(), tabs, "nothing was opened in a tab");
    a.plan_close();
    let s = a.task.as_ref().expect("the window is back");
    assert!(!s.files[0].done, "Escape left the file alone");
}

#[test]
fn show_what_is_sent_puts_the_request_in_a_read_only_tab_and_parks_the_window() {
    let (mut a, dir) = ai_open("task-sent", TaskKind::File, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text]);
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text("TASKFILE: by dish");
    }
    a.task_show_sent();
    assert!(a.task.is_none(), "the window is parked");
    assert!(a.task_parked.is_some());
    let doc = a.docs.active_doc().expect("a tab");
    match &doc.state {
        crate::docs::DocState::Ready(r) => assert!(r.read_only),
        _ => panic!("the tab is ready"),
    }
    let text = doc.ready().expect("read").buffer.rope().to_string();
    assert!(text.contains("TASKFILE: by dish"), "{text}");
    assert!(text.contains("pasta.md"));
    assert!(
        !text.contains(&dir.to_string_lossy().to_string()),
        "no path"
    );
    a.task_open(TaskKind::File, Vec::new());
    assert!(a.task.is_some());
    assert!(a.task_parked.is_none());
}

#[test]
fn rewrite_with_the_ai_off_opens_the_settings_and_sends_nothing() {
    let (mut a, dir) = open("task-off-rw", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_run();
    assert!(a.task.as_ref().expect("open").asking.is_none());
    assert!(a.ui.settings.is_some(), "Settings opens on AI");
}

fn parts_files(a: &mut App, dir: &Path) -> (PathBuf, PathBuf) {
    let source = dir.join("uncategorized.md");
    std::fs::write(&source, "# Unfiled\n\nFirst sauce.\n").unwrap();
    let note = pasta(dir);
    a.task_add_paths(vec![source.clone(), note.clone()]);
    (source, note)
}

fn choose_parts_source(a: &mut App) {
    let s = a.task.as_mut().unwrap();
    s.parts.select_source(0);
    s.recount_limit();
}

fn parts_ready_for_enter(tag: &str) -> (App, PathBuf) {
    let (mut a, dir) = ai_open(tag, TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    (a, dir)
}

fn task_enter(a: &mut App, repeat: bool) {
    a.key_event(crate::keys::Key::Name(KeyName::Enter), None, repeat);
}

fn task_enter_requires_a_fresh_press(a: &mut App) {
    assert_eq!(a.task_sent.requests, 0, "the overlay took the first press");
    task_enter(a, true);
    assert_eq!(a.task_sent.requests, 0, "holding Enter left the task ready");
    task_enter(a, false);
    assert_eq!(a.task_sent.requests, 1, "a fresh press sent the request");
}

#[test]
fn task_enter_from_the_native_picker_is_ignored_until_its_answer() {
    for picked in [false, true] {
        let (mut a, dir) = parts_ready_for_enter("enter-native-picker");
        let task = a.task.as_ref().unwrap().id;
        let extra = dir.join("bread.md");
        std::fs::write(&extra, "# Bread\n\nBake it.\n").unwrap();
        // The picker returned. winit can still deliver keys from its nested loop
        // before the posted reply, even a key down with repeat=false.
        a.dialog_busy = true;
        task_enter(&mut a, false);
        assert_eq!(a.task_sent.requests, 0, "the picker still owns the key");
        a.woken(Wake::TaskFiles(
            task,
            if picked { vec![extra] } else { Vec::new() },
        ));
        assert_eq!(
            a.task.as_ref().unwrap().files.len(),
            if picked { 3 } else { 2 }
        );
        task_enter(&mut a, false);
        assert_eq!(a.task_sent.requests, 1, "the reply restores the keyboard");
    }
}

#[test]
fn task_enter_repeated_after_the_native_picker_closes_does_not_send() {
    let (mut a, _) = parts_ready_for_enter("enter-native-repeat");
    let task = a.task.as_ref().unwrap().id;
    a.dialog_busy = true;
    a.woken(Wake::TaskFiles(task, Vec::new()));
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_picker_answer_stays_with_its_task_window() {
    let (mut a, dir) = parts_ready_for_enter("enter-picker-task");
    let task = a.task.as_ref().unwrap().id;
    a.dialog_busy = true;
    a.task_close();
    a.task_open(TaskKind::Parts, Vec::new());
    a.woken(Wake::TaskFiles(task, vec![pasta(&dir)]));
    assert!(!a.dialog_busy);
    assert!(a.task.as_ref().unwrap().files.is_empty());
}

#[test]
fn task_enter_closes_add_without_sending() {
    let (mut a, _) = parts_ready_for_enter("enter-add");
    a.task_act(Hit::AddFiles);
    assert!(a.task.as_ref().unwrap().add_open);
    task_enter(&mut a, false);
    assert!(!a.task.as_ref().unwrap().add_open);
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_enter_closes_options_without_sending() {
    let (mut a, dir) = ai_open("enter-options", TaskKind::Notes, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    with_group(&mut a, "Recipes");
    a.task_act(Hit::Options);
    assert!(a.task.as_ref().unwrap().options_open);
    task_enter(&mut a, false);
    assert_eq!(a.task_sent.requests, 0, "closing Options sends nothing");
    assert!(!a.task.as_ref().unwrap().options_open);
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn a_run_button_press_only_dismisses_the_task_options_popover() {
    let (mut a, dir) = ai_open("click-options", TaskKind::Notes, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    with_group(&mut a, "Recipes");
    a.task_act(Hit::Options);
    a.compose();
    let s = a.task.as_ref().unwrap();
    let (_, rect) = s.hits.iter().find(|(h, _)| *h == Hit::Primary).unwrap();
    assert_eq!(s.hit_at(rect.cx(), rect.cy()), Some(Hit::Primary));
    a.ui.mouse = (rect.cx(), rect.cy());
    a.task_press();
    a.task_release();
    let s = a.task.as_ref().unwrap();
    assert!(!s.options_open);
    assert!(s.asking.is_none());
    assert_eq!(a.task_sent.requests, 0);
}

#[test]
fn task_enter_picks_history_without_sending() {
    let (mut a, _) = parts_ready_for_enter("enter-history");
    a.task_history_record(TaskKind::Parts, "File it by subject");
    a.task_act(Hit::HistoryButton);
    assert!(a.task.as_ref().unwrap().history_open);
    a.key_event(crate::keys::Key::Name(KeyName::Down), None, false);
    task_enter(&mut a, false);
    let s = a.task.as_ref().unwrap();
    assert!(!s.history_open);
    assert_eq!(s.instruction.text(), "File it by subject");
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_enter_picks_a_destination_without_sending() {
    let (mut a, dir) = ai_open("enter-destination", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_act(Hit::Dest);
    assert!(a.task.as_ref().unwrap().dest_open);
    // With no groups, Down reaches the last row, "Decide on the plan".
    a.key_event(crate::keys::Key::Name(KeyName::Down), None, true);
    task_enter(&mut a, false);
    let s = a.task.as_ref().unwrap();
    assert!(!s.dest_open);
    assert!(matches!(s.dest, DestChoice::Decide));
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_enter_names_a_new_destination_without_sending() {
    let (mut a, dir) = ai_open("enter-new-group", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_act(Hit::Dest);
    task_enter(&mut a, false);
    let s = a.task.as_mut().unwrap();
    assert_eq!(s.focus, Focus::NewGroup);
    s.new_group.as_mut().unwrap().set_text("Recipes");
    task_enter(&mut a, false);
    assert!(dir.join("library/Recipes.md").is_file());
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_enter_picks_a_source_without_sending() {
    let (mut a, _) = parts_ready_for_enter("enter-source");
    a.compose();
    a.task_act(Hit::PartsSource);
    assert!(a.task.as_ref().unwrap().parts.picker.is_open());
    task_enter(&mut a, false);
    let s = a.task.as_ref().unwrap();
    assert!(!s.parts.picker.is_open());
    assert_eq!(s.parts.source(), Some(0));
    task_enter_requires_a_fresh_press(&mut a);
}

#[test]
fn task_enter_confirms_the_field_menu_without_sending() {
    let (mut a, _) = parts_ready_for_enter("enter-edit-menu");
    instruct(&mut a, "File by subject");
    a.compose();
    let (x, y) = centre_of(&a, Hit::Field).unwrap();
    a.pointer_moved(x, y);
    a.task_right_press();
    assert!(a.task_edit_menu_open());
    a.key_event(crate::keys::Key::Name(KeyName::End), None, false);
    task_enter(&mut a, false);
    assert!(!a.task_edit_menu_open());
    let s = a.task.as_ref().unwrap();
    assert_eq!(
        s.instruction.selection_for_export(),
        Some("File by subject")
    );
    task_enter_requires_a_fresh_press(&mut a);
}

fn review_parts_click(a: &mut App, at: (f32, f32)) {
    a.pointer_moved(at.0, at.1);
    a.task_press();
    a.task_release();
}

#[test]
fn review_parts_mouse_picker_returns_typing_to_the_instruction() {
    let (mut a, dir) = open("parts-mouse-source", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    for keyboard_opened in [false, true] {
        a.compose();
        if keyboard_opened {
            a.task_key(Some(KeyName::Tab), None);
            a.task_key(Some(KeyName::Down), None);
        } else {
            let field = centre_of(&a, Hit::PartsSource).unwrap();
            review_parts_click(&mut a, field);
        }
        a.compose();
        // Choose the same row again on the second pass (the toolkit reports Closed, not Changed).
        let row = a
            .task
            .as_ref()
            .unwrap()
            .parts
            .picker
            .menu()
            .unwrap()
            .row_rect(1);
        review_parts_click(&mut a, (row.cx(), row.cy()));
        a.task_key(Some(KeyName::Char('p')), Some("p"));
        let s = a.task.as_ref().unwrap();
        assert!(!s.parts.picker.is_open() && !s.parts.key_focus);
        assert_eq!(s.focus, Focus::Instruction);
        assert_eq!(s.parts.source(), Some(0), "p must not pick pasta");
        assert!(!s.instruction.text().is_empty());
    }
}

#[test]
fn review_parts_mouse_source_mode_returns_typing_to_the_instruction() {
    let (mut a, dir) = open("parts-mouse-mode", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    for _ in 0..2 {
        a.task_key(Some(KeyName::Tab), None);
    }
    assert_eq!(a.task.as_ref().unwrap().focus, Focus::SourceMode);
    a.compose();
    let button = centre_of(&a, Hit::PartsTake(false)).unwrap();
    review_parts_click(&mut a, button);
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    let s = a.task.as_ref().unwrap();
    assert!(!s.parts.take && !s.parts.key_focus);
    assert_eq!(s.focus, Focus::Instruction);
    assert_eq!(s.instruction.text(), "p");
}

fn click_a_note_after_tabbing_to_source_control(tabs: usize, focus: Focus) {
    let (mut a, dir) = open("parts-click-away", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    for _ in 0..tabs {
        a.task_key(Some(KeyName::Tab), None);
    }
    a.compose();
    assert_eq!(a.task.as_ref().unwrap().focus, focus);
    let row = centre_of(&a, Hit::File(1)).unwrap();
    review_parts_click(&mut a, row);
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    let s = a.task.as_ref().unwrap();
    assert!(!s.files[1].ticked && !s.parts.key_focus);
    assert_eq!(s.parts.source(), Some(0), "p must not pick pasta");
    assert_eq!(s.focus, Focus::Instruction);
    assert_eq!(s.instruction.text(), "p");
}

#[test]
fn review_parts_clicking_a_note_leaves_take_from_focus() {
    click_a_note_after_tabbing_to_source_control(1, Focus::TakeFrom);
}

#[test]
fn review_parts_clicking_a_note_leaves_source_mode_focus() {
    click_a_note_after_tabbing_to_source_control(2, Focus::SourceMode);
}

fn review_parts_keep_plan(a: &mut App) {
    let s = a.task.as_mut().unwrap();
    s.ai_on = true;
    let input = crate::task_ui::parts_state::PartsInput::read(s).unwrap();
    let plan = input
        .parse(r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":1}]}"#)
        .unwrap();
    a.parts_plan_ready(plan, input, None);
    a.parts_back();
    a.task.as_mut().unwrap().notice = None;
}

#[test]
fn review_parts_stale_plan_loses_its_count_but_is_retained() {
    let (mut a, dir) = open("parts-stale-count", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    review_parts_keep_plan(&mut a);
    let counts = a.task.as_ref().unwrap().summary();
    assert_eq!(counts, "1 part · 1 ticked · 0 new headings");
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    let s = a.task.as_ref().unwrap();
    assert!(!s.parts_ready_for_setup());
    assert!(s.summary().contains("into 1 note · about"));
    assert!(s.parts.ready.is_some());
}

#[test]
fn review_parts_stale_plan_loses_its_mode_line() {
    let (mut a, dir) = open("parts-stale-mode", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    review_parts_keep_plan(&mut a);
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    a.compose();
    let kept = a.screen.pixels.clone();
    let s = a.task.as_mut().unwrap();
    s.parts.ready = None;
    s.tick += 1;
    a.redraw();
    a.compose();
    let card = crate::task_ui::card(1280.0, 800.0);
    for y in (card.bottom() as usize - 38)..(card.bottom() as usize - 14) {
        let left = (y * 1280 + card.x as usize + 24) * 4;
        let right = left + 250 * 4;
        assert!(
            kept[left..right] == a.screen.pixels[left..right],
            "stale mode line at row {y}"
        );
    }
}

#[test]
fn review_parts_source_mode_keeps_the_plan_and_updates_its_input() {
    let (mut a, dir) = ai_open("parts-mode-kept", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    review_parts_keep_plan(&mut a);
    for take in [false, true] {
        a.task_act(Hit::PartsTake(take));
        let s = a.task.as_ref().unwrap();
        assert!(s.parts_ready_for_setup());
        assert_eq!(s.primary_label(), "Review the plan");
        a.task_run();
        assert_eq!(a.task_sent.requests, 0);
        assert!(a.parts_review_open());
        assert_eq!(a.parts_review.as_ref().unwrap().files.take, take);
        a.parts_back();
    }
}

fn review_parts_offer(tag: &str) -> App {
    let (mut a, dir) = open(tag, TaskKind::Parts, Vec::new());
    let (source, note) = parts_files(&mut a, &dir);
    let s = a.task.as_mut().unwrap();
    s.files.truncate(1);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().parts.peers = Some(crate::task_ui::parts_state::PeerOffer {
        group: "Recipes".into(),
        paths: vec![note],
    });
    open_now(&mut a, &source);
    a
}

#[test]
fn review_parts_escape_closes_add_then_leaves_instruction_then_declines_offer() {
    let mut a = review_parts_offer("parts-offer-escape");
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    a.task_add_menu();
    assert!(a.task.as_ref().unwrap().add_open);
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().unwrap();
    assert!(!s.add_open && s.has_offer());
    assert_eq!(s.focus, Focus::Instruction);
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().unwrap();
    assert!(s.has_offer());
    assert_eq!(s.focus, Focus::None);
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().unwrap();
    assert!(!s.has_offer());
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.instruction.text(), "p");
}

#[test]
fn review_parts_enter_in_add_menu_does_not_accept_the_offer() {
    let mut a = review_parts_offer("parts-offer-add-enter");
    a.task_add_menu();
    assert!(a.task.as_ref().unwrap().add_open);
    a.task_key(Some(KeyName::Enter), None);
    let s = a.task.as_ref().unwrap();
    assert!(!s.add_open && s.has_offer());
    a.task_key(Some(KeyName::Enter), None);
    assert!(!a.task.as_ref().unwrap().has_offer());
}

#[test]
fn review_parts_enter_with_words_accepts_the_offer_like_a_folder_question() {
    let mut a = review_parts_offer("parts-offer-field-enter");
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    a.task_key(Some(KeyName::Enter), None);
    assert!(!a.task.as_ref().unwrap().has_offer());
    read_folder(&mut a);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.taking_part(), [1]);
    assert_eq!(s.instruction.text(), "p");
}

#[test]
fn review_parts_open_picker_takes_escape_and_enter_before_the_offer() {
    let mut a = review_parts_offer("parts-offer-picker");
    a.compose();
    a.task_key(Some(KeyName::Tab), None);
    a.task_key(Some(KeyName::Enter), None);
    assert!(a.task.as_ref().unwrap().parts.picker.is_open());
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().unwrap();
    assert!(!s.parts.picker.is_open() && s.has_offer());
    a.task_key(Some(KeyName::Down), None);
    a.task_key(Some(KeyName::Enter), None);
    let s = a.task.as_ref().unwrap();
    assert!(!s.parts.picker.is_open() && s.has_offer());
}

#[test]
fn review_parts_sent_text_uses_the_in_flight_snapshot_even_after_a_disk_edit() {
    let (mut a, dir) = ai_open("parts-sent-live", TaskKind::Parts, Vec::new());
    let (source, _) = parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    let sent = a.task_request_text().unwrap();
    a.task_run();
    assert!(a.task.as_ref().unwrap().busy());
    std::fs::write(source, "# Changed on disk\n").unwrap();
    assert_eq!(a.task_request_text().unwrap(), sent);
}

#[test]
fn review_parts_sent_text_includes_the_retry_instruction() {
    use mdshared_app::parts;
    let (mut a, dir) = ai_open("parts-sent-retry", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    let original = a.task_request_text().unwrap();
    a.task_run();
    a.task_done("{}");
    let retry = &a.task.as_ref().unwrap().asking.as_ref().unwrap().prompt;
    let sent = format!("SYSTEM:\n{}\n\nPROMPT:\n{retry}", parts::SYSTEM_NEW);
    assert_eq!(a.task_sent.requests, 2);
    assert_ne!(original, sent);
    assert_eq!(a.task_request_text().unwrap(), sent);
}

#[test]
fn review_parts_show_sent_keeps_the_request_running_and_follows_the_retry() {
    use crate::sent_card::CardHit;
    let (mut a, dir) = ai_open("parts-sent-card", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.task_run();
    let sent = a.task_request_text().unwrap();
    a.task_act(Hit::ShowSent);
    a.compose();
    let card = a
        .task
        .as_ref()
        .unwrap()
        .sent
        .as_ref()
        .expect("preview opens");
    assert_eq!(card.text, sent);
    assert!(card.hits.iter().all(|(hit, _)| *hit != CardHit::OpenTab));
    assert!(a.task_parked.is_none());
    a.task_done("{}");
    let retry = a.task_request_text().unwrap();
    assert_ne!(retry, sent);
    assert_eq!(a.task.as_ref().unwrap().sent.as_ref().unwrap().text, retry);
    a.task_done(r#"{"parts":[]}"#);
    assert!(
        !a.parts_review_open(),
        "the sent card stays in front of the arriving answer"
    );
    a.key_pressed(crate::keys::Key::Name(KeyName::Escape), None);
    let s = a.task.as_ref().unwrap();
    assert!(s.sent.is_none() && s.parts.ready.is_some());
    assert!(
        a.parts_review_open(),
        "closing the sent card reveals the answer"
    );
}

#[test]
fn review_parts_size_guard_does_not_exclude_loaded_edit_each_text() {
    let (mut a, dir) = open("parts-rewrite-size", TaskKind::Rewrite, Vec::new());
    let big = dir.join("long.md");
    std::fs::write(&big, "a".repeat(1800)).unwrap();
    a.task_add_paths(vec![big, pasta(&dir)]);
    let s = a.task.as_mut().unwrap();
    s.limits.rewrite_bytes = 1000;
    s.limits.rewrite_files = 1;
    s.recount_limit();
    assert_eq!(
        s.reason_of(0),
        None,
        "already-loaded Edit each text is still eligible"
    );
    assert_eq!(
        s.taking_part(),
        [0],
        "it still counts toward the file limit"
    );
    assert_eq!(s.reason_of(1).as_deref(), Some("only 1 files a run"));
    s.toggle(0);
    s.toggle(1);
    assert_eq!(s.reason_of(0).as_deref(), Some("only 1 files a run"));
    s.set_task(TaskKind::Parts);
    assert!(s.reason_of(0).unwrap().contains("too long for one request"));
}

fn review_parts_refusal(tag: &str) -> App {
    let (mut a, dir) = ai_open(tag, TaskKind::Parts, Vec::new());
    let (source, _) = parts_files(&mut a, &dir);
    let extra = dir.join("bread.md");
    std::fs::write(&extra, "# Bread\n").unwrap();
    a.task_add_paths(vec![extra]);
    choose_parts_source(&mut a);
    std::fs::write(source, "abc\n".repeat(46_000)).unwrap();
    a.task_run();
    assert!(
        a.task
            .as_ref()
            .unwrap()
            .blocked
            .as_deref()
            .unwrap()
            .starts_with("Too much")
    );
    assert_eq!(a.task_sent.requests, 0);
    a
}

#[test]
fn review_parts_ticking_or_unticking_replaces_refusal_with_request_size() {
    let mut a = review_parts_refusal("parts-refusal-tick");
    for notes in [1, 2] {
        a.task_act(Hit::File(2));
        let s = a.task.as_ref().unwrap();
        assert!(s.blocked.is_none());
        assert!(s.summary().contains(&format!("into {notes} note")));
        assert!(s.summary().contains("KB in 1 request"));
        a.task_run();
        assert!(a.task.as_ref().unwrap().blocked.is_some());
    }
}

#[test]
fn review_parts_editing_or_picking_instruction_replaces_refusal_with_request_size() {
    let mut a = review_parts_refusal("parts-refusal-instruction");
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    let s = a.task.as_mut().unwrap();
    assert!(s.blocked.is_none() && s.summary().contains("KB in 1 request"));
    s.prompts.push(mdedit_core::ai::SavedPrompt {
        kind: mdedit_core::ai::PromptKind::Parts,
        name: "Recipe".into(),
        instruction: "File recipes.".into(),
    });
    a.task_run();
    assert!(a.task.as_ref().unwrap().blocked.is_some());
    a.task_act(Hit::Prompt(0));
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.instruction.text(), "File recipes.");
    assert!(s.blocked.is_none() && s.summary().contains("KB in 1 request"));
}

#[test]
fn parts_requires_a_source_and_never_ticks_its_source() {
    use crate::task_ui::parts_state::CHOOSE_SOURCE;
    let (mut a, dir) = ai_open("parts-source", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    assert_eq!(
        a.task.as_ref().unwrap().primary_blocked().as_deref(),
        Some(CHOOSE_SOURCE)
    );
    a.task_run();
    assert!(a.task.as_ref().unwrap().asking.is_none());
    choose_parts_source(&mut a);
    let s = a.task.as_mut().unwrap();
    assert_eq!(s.taking_part(), [1]);
    assert_eq!(s.primary_label(), "Make the plan for 1 note");
    s.toggle(0);
    assert!(
        s.files[0].ticked,
        "the source's ordinary file tick is undisturbed"
    );
}

/// With no note ticked to file into, File its parts still runs: only the source is in the
/// request, it asks with the new-notes system text, and the answer's new note is on the card
/// (ai-tasks-next-plan 3.1, 3.5).
#[test]
fn parts_with_no_note_ticked_sends_only_the_source_and_proposes_new_notes() {
    use crate::task_ui::parts_state::NOTHING_TICKED;
    use mdshared_app::parts;
    let (mut a, dir) = ai_open("parts-new-only", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    let s = a.task.as_mut().unwrap();
    s.toggle(1);
    assert_eq!(s.count(), 0);
    assert_eq!(s.primary_blocked(), None, "nothing ticked is not refused");
    assert_eq!(s.primary_label(), "Make the plan for new notes");
    assert!(s.summary().starts_with("uncategorized.md into new notes"));
    assert!(NOTHING_TICKED.contains("EVERY PART GOES TO A NEW NOTE"));
    s.instruction.set_text("PARTSNEW");
    let shown = a.task_request_text().unwrap();
    assert!(shown.starts_with(&format!("SYSTEM:\n{}\n\nPROMPT:\n", parts::SYSTEM_NEW)));
    assert!(
        shown.contains("First sauce.") && !shown.contains("<note") && !shown.contains("Boil it.")
    );
    a.task_run();
    assert_eq!(a.task_sent.requests, 1);
    wait(&mut a, |a| a.parts_review.is_some());
    let card = a.parts_review.as_ref().expect("the card with a new note");
    let notes: Vec<_> = card
        .plan
        .new_notes()
        .map(|(_, n)| n.file_name.clone())
        .collect();
    assert_eq!(notes, ["sauces.md"]);
    assert_eq!(card.apply_label().as_deref(), Some("File 1 part"));
}

#[test]
fn parts_leaves_pictures_and_oversize_or_non_utf8_notes_out_with_reasons() {
    let (mut a, dir) = open("parts-file-reasons", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    let big = dir.join("big.md");
    let legacy = dir.join("legacy.md");
    let picture = dir.join("picture.jpg");
    std::fs::write(&big, "# Too long\n".repeat(20_000)).unwrap();
    std::fs::write(&legacy, b"# Caf\xe9\n\nBien s\xfbr.\n").unwrap();
    std::fs::write(&picture, b"not read").unwrap();
    a.task_add_paths(vec![big, legacy, picture]);
    let s = a.task.as_ref().unwrap();
    assert!(s.reason_of(2).unwrap().contains("too long for one request"));
    assert!(s.reason_of(3).unwrap().contains("not UTF-8"));
    assert_eq!(
        s.reason_of(4).as_deref(),
        Some("a picture: not sent for this task")
    );
    assert_eq!(
        s.parts.picker.len(),
        3,
        "placeholder and the two eligible notes"
    );
}

#[test]
fn parts_unticks_notes_past_200_without_counting_the_source() {
    let (mut a, dir) = open("parts-note-cap", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    let more = (0..200)
        .map(|i| {
            let p = dir.join(format!("note-{i}.md"));
            std::fs::write(&p, "# Note\n").unwrap();
            p
        })
        .collect();
    a.task_add_paths(more);
    choose_parts_source(&mut a);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.count(), mdshared_app::parts::MAX_NOTES);
    assert!(s.files[200..].iter().any(|f| !f.ticked));
    assert_eq!(s.reason_of(201).as_deref(), Some("only 200 notes a run"));
    assert!(s.reason_of(0).is_none());
}

#[test]
fn parts_with_the_ai_off_opens_settings_without_a_request() {
    let (mut a, dir) = open("parts-ai-off", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task_run();
    assert!(a.ui.settings.is_some());
    assert!(a.task.as_ref().unwrap().asking.is_none());
    assert_eq!(a.task_sent.requests, 0);
    assert!(a.task_request_text().unwrap().contains("Nothing is sent."));
}

#[test]
fn parts_shows_the_exact_prompt_and_rereads_both_source_and_notes_at_send() {
    use mdshared_app::parts;
    let (mut a, dir) = ai_open("parts-bytes", TaskKind::Parts, Vec::new());
    let (source, note) = parts_files(&mut a, &dir);
    let extra = dir.join("unticked.md");
    std::fs::write(&extra, "# Never sent\n").unwrap();
    a.task_add_paths(vec![extra]);
    choose_parts_source(&mut a);
    let s = a.task.as_mut().unwrap();
    s.toggle(2);
    s.instruction.set_text("PARTSSLOW");
    let first = a.task_request_text().unwrap();
    assert!(first.contains("First sauce.") && first.contains("# Pasta"));
    std::fs::write(&source, "\u{feff}# Unfiled\r\n\r\nFresh source.\r\n").unwrap();
    std::fs::write(&note, "# Fresh note heading\n\nFresh note paragraph.\n").unwrap();
    let expected = a.task_request_text().unwrap();
    assert!(expected.contains("3 Fresh source.") && expected.contains("# Fresh note heading"));
    assert!(!expected.contains("First sauce.") && !expected.contains("Never sent"));
    assert!(!expected.contains(&dir.to_string_lossy().to_string()));
    assert!(expected.starts_with(&format!("SYSTEM:\n{}\n\nPROMPT:\n", parts::SYSTEM_NEW)));
    a.task_run();
    let s = a.task.as_ref().unwrap();
    let pending = s.parts.pending.as_ref().unwrap();
    assert_eq!(
        pending.input.source.text,
        "\u{feff}# Unfiled\r\n\r\nFresh source.\r\n"
    );
    assert_eq!(
        expected,
        format!(
            "SYSTEM:\n{}\n\nPROMPT:\n{}",
            parts::SYSTEM_NEW,
            s.asking.as_ref().unwrap().prompt
        )
    );
    assert_eq!(a.task_sent.requests, 1);
}

#[test]
fn parts_falls_back_to_headings_then_refuses_a_source_that_does_not_fit() {
    let (mut a, dir) = ai_open("parts-too-large", TaskKind::Parts, Vec::new());
    let (source, note) = parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    std::fs::write(&source, "x".repeat(180_000)).unwrap();
    std::fs::write(
        &note,
        format!(
            "# Pasta\n\n{}",
            ("long paragraph ".repeat(8) + "\n\n").repeat(1250)
        ),
    )
    .unwrap();
    a.task_run();
    let s = a.task.as_ref().unwrap();
    assert!(s.parts.pending.as_ref().unwrap().request.headings_only);
    assert!(!s.asking.as_ref().unwrap().prompt.contains("long paragraph"));
    a.task_cancel_request();
    // Numbering the source's short lines makes the request too long even with headings only.
    std::fs::write(&source, "abc\n".repeat(46_000)).unwrap();
    a.task_run();
    let s = a.task.as_ref().unwrap();
    assert!(s.asking.is_none());
    let why = s.blocked.as_deref().unwrap();
    assert!(
        why.contains("Too much for one request: uncategorized.md") && why.contains("of 200 KB")
    );
    assert_eq!(a.task_sent.requests, 1, "no second request was sent");
}

#[test]
fn parts_escape_stops_and_writes_nothing_even_if_an_answer_arrives_late() {
    let (mut a, dir) = ai_open("parts-escape", TaskKind::Parts, Vec::new());
    let (source, note) = parts_files(&mut a, &dir);
    let originals = [
        std::fs::read(&source).unwrap(),
        std::fs::read(&note).unwrap(),
    ];
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.task_run();
    assert!(a.task.as_ref().unwrap().parts.pending.is_some());
    a.task_key(Some(KeyName::Escape), None);
    a.task_done(r#"{"parts":[{"from":3,"to":3,"note":0,"confidence":1}]}"#);
    let s = a.task.as_ref().unwrap();
    assert!(s.asking.is_none() && s.parts.pending.is_none() && s.parts.ready.is_none());
    assert_eq!(s.notice.as_deref(), Some("Stopped."));
    assert_eq!(s.instruction.text(), "PARTSSLOW");
    assert_eq!(std::fs::read(source).unwrap(), originals[0]);
    assert_eq!(std::fs::read(note).unwrap(), originals[1]);
    assert!(!dir.join("library/.runs").exists());
}

#[test]
fn parts_retries_once_and_holds_the_previous_plan_if_the_next_answer_fails() {
    let (mut a, dir) = ai_open("parts-retry", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSRETRY");
    a.task_run();
    wait(&mut a, |a| a.task.as_ref().unwrap().parts.ready.is_some());
    assert_eq!(a.task_sent.requests, 2);
    assert!(a.parts_review_open());
    assert_eq!(a.parts_review.as_ref().unwrap().plan.parts().len(), 1);
    a.parts_back();
    assert!(!a.parts_review_open());
    a.task_run();
    assert!(
        a.parts_review_open(),
        "the primary button reopens the parked plan"
    );
    assert_eq!(a.task_sent.requests, 2);
    a.parts_back();
    let s = a.task.as_mut().unwrap();
    assert_eq!(s.primary_label(), "Review the plan");
    s.instruction.set_text("PARTSBAD");
    a.task_run();
    wait(&mut a, |a| a.task.as_ref().unwrap().asking.is_none());
    let s = a.task.as_ref().unwrap();
    assert_eq!(a.task_sent.requests, 4);
    assert!(s.parts.ready.is_some());
    assert_eq!(
        s.blocked.as_deref(),
        Some("The answer could not be read: it had no \"parts\" array.")
    );
}

#[test]
fn parts_tab_order_picker_keys_and_source_mode_are_live() {
    let (mut a, dir) = open("parts-keys", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    a.compose();
    a.task_key(Some(KeyName::Tab), None);
    assert_eq!(a.task.as_ref().unwrap().focus, Focus::TakeFrom);
    a.task_key(Some(KeyName::Down), None);
    assert!(a.task.as_ref().unwrap().parts.picker.is_open());
    a.compose();
    a.task_key(Some(KeyName::Char('p')), Some("p"));
    a.task_key(Some(KeyName::Enter), None);
    assert_eq!(
        a.task.as_ref().unwrap().parts.source(),
        Some(1),
        "type-ahead picks pasta"
    );
    a.task_key(Some(KeyName::Space), None);
    a.task_key(Some(KeyName::Escape), None);
    assert!(!a.task.as_ref().unwrap().parts.picker.is_open());
    assert_eq!(a.task.as_ref().unwrap().parts.source(), Some(1));
    a.task_key(Some(KeyName::Tab), None);
    assert_eq!(a.task.as_ref().unwrap().focus, Focus::SourceMode);
    a.task_key(Some(KeyName::Right), None);
    assert!(!a.task.as_ref().unwrap().parts.take);
    assert!(!a.docs.prefs.ai_parts_take);
    a.task_key(Some(KeyName::Left), None);
    assert!(a.task.as_ref().unwrap().parts.take);
    a.mods.shift = true;
    a.task_key(Some(KeyName::Tab), None);
    assert_eq!(a.task.as_ref().unwrap().focus, Focus::TakeFrom);
    a.task_key(Some(KeyName::Tab), None);
    assert_eq!(a.task.as_ref().unwrap().focus, Focus::Instruction);
}

#[test]
fn parts_focus_stops_do_not_change_the_other_tasks_tab_order() {
    let (mut a, _) = open("parts-keeps-tab-order", TaskKind::File, Vec::new());
    for task in [
        TaskKind::Notes,
        TaskKind::Rewrite,
        TaskKind::Split,
        TaskKind::File,
    ] {
        a.task_act(Hit::Kind(task));
        if let Some(s) = a.task.as_mut() {
            s.new_group = None;
            s.focus = Focus::Instruction;
        }
        a.task_key(Some(KeyName::Tab), None);
        let expected = if task == TaskKind::File {
            Focus::Section
        } else {
            Focus::Instruction
        };
        assert_eq!(a.task.as_ref().unwrap().focus, expected, "{task:?}");
        a.task_key(Some(KeyName::Tab), None);
        assert_eq!(
            a.task.as_ref().unwrap().focus,
            Focus::Instruction,
            "{task:?}"
        );
    }
}

#[test]
fn parts_stop_keeps_the_setup_and_reports_streamed_characters() {
    let (mut a, dir) = ai_open("parts-stop", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.task_run();
    wait(&mut a, |a| {
        a.task
            .as_ref()
            .unwrap()
            .asking
            .as_ref()
            .is_some_and(|r| r.chars == 1240)
    });
    assert_eq!(
        a.task
            .as_ref()
            .unwrap()
            .asking
            .as_ref()
            .unwrap()
            .chars_back()
            .as_deref(),
        Some("1,240 characters back")
    );
    a.task_act(Hit::Primary);
    let s = a.task.as_ref().unwrap();
    assert!(!s.busy());
    assert_eq!(s.notice.as_deref(), Some("Stopped."));
    assert_eq!(s.instruction.text(), "PARTSSLOW");
    assert_eq!(s.taking_part(), [1]);
}

#[test]
fn stop_and_cancel_stop_file_them_and_edit_each_without_closing() {
    for kind in [TaskKind::File, TaskKind::Rewrite] {
        for button in [Hit::Primary, Hit::Cancel] {
            let (mut a, dir) = ai_open("parts-stop-other-task", kind, Vec::new());
            a.task_add_paths(vec![pasta(&dir)]);
            a.task
                .as_mut()
                .unwrap()
                .instruction
                .set_text("Keep the instruction.");
            a.task_run();
            assert!(a.task.as_ref().unwrap().busy());
            a.task_act(button);
            let s = a.task.as_ref().unwrap();
            assert!(!s.busy(), "{kind:?} {button:?}");
            assert_eq!(s.notice.as_deref(), Some("Stopped."));
            assert_eq!(s.instruction.text(), "Keep the instruction.");
            assert_eq!(s.files.len(), 1);
        }
    }
}

#[test]
fn switching_tasks_with_a_plan_warns_once_before_dropping_it() {
    let (mut a, dir) = ai_open("parts-switch-kept", TaskKind::Parts, Vec::new());
    parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task_run();
    wait(&mut a, |a| a.task.as_ref().unwrap().parts.ready.is_some());
    a.parts_back();
    let switch = Hit::Kind(TaskKind::File);
    a.task_act(switch);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.task, TaskKind::Parts);
    assert!(s.parts.ready.is_some());
    assert_eq!(
        s.notice.as_deref(),
        Some("A plan is kept. Switch again to drop it.")
    );
    a.task_act(switch);
    assert_eq!(a.task.as_ref().unwrap().task, TaskKind::File);
    assert!(a.task.as_ref().unwrap().parts.ready.is_none());
    assert!(a.parts_review.is_none());
}

#[test]
fn the_task_instruction_takes_drag_and_edit_menu_and_lets_go_on_focus_loss() {
    let (mut a, _) = open("parts-field-input", TaskKind::Parts, Vec::new());
    a.task
        .as_mut()
        .unwrap()
        .instruction
        .set_text("Keep all of this.");
    a.compose();
    let area = a
        .task
        .as_ref()
        .unwrap()
        .field_area(Focus::Instruction)
        .unwrap();
    let r = area.frame();
    a.pointer_moved(r.x + 2.0, r.cy());
    a.task_press();
    a.pointer_moved(r.right() - 2.0, r.cy());
    let s = a.task.as_ref().unwrap();
    assert!(s.field_inputs[0].is_dragging());
    assert_eq!(
        s.instruction.selection_for_export(),
        Some("Keep all of this.")
    );
    a.end_held();
    assert!(!a.task.as_ref().unwrap().field_inputs[0].is_dragging());
    a.task_right_press();
    assert!(a.task_edit_menu_open());
    a.task_key(Some(KeyName::Escape), None);
    assert!(!a.task_edit_menu_open());
    assert_eq!(
        a.task.as_ref().unwrap().instruction.selection_for_export(),
        Some("Keep all of this.")
    );
}

#[test]
fn escape_stops_the_request_then_closes_the_window() {
    let dir = scratch("task-stop");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let mut files = Vec::new();
    for i in 0..2 {
        let p = dir.join(format!("n{i}.md"));
        std::fs::write(&p, "# N\n").expect("n");
        files.push(p);
    }
    let (mut a, _dir) = ai_open("task-stop-ai", TaskKind::File, files);
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text("TASKFILE: by name");
    }
    a.task_run();
    assert!(a.task.as_ref().expect("open").asking.is_some());
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().expect("the window stays");
    assert!(s.asking.is_none(), "the request is stopped");
    // Then (the hand-driven run, finding 2) Escape says once what closing drops, and closes.
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task.as_ref().expect("open").esc_warned);
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task.is_none(), "then Escape closes it");
}

#[test]
fn a_file_the_model_did_not_place_is_not_written() {
    let dir = scratch("task-unplaced");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let other = dir.join("orphan.md");
    std::fs::write(&other, "# Orphan\n").expect("orphan");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text, other.clone()]);
    with_group(&mut a, "Recipes");
    if let Some(s) = a.task.as_mut() {
        s.planned = true;
        s.files[0].title = Some("Pasta".to_string());
        s.files[0].sections = vec!["Food".to_string()];
        // The second is left as the model left it: no title, no section, no place, still ticked.
        s.files[1].ticked = true;
    }
    assert_eq!(a.task.as_ref().expect("open").count(), 1);
    a.task_file_write();
    let body = std::fs::read_to_string(dir.join("library").join("Recipes.md")).expect("group");
    assert!(body.contains("[Pasta]"), "{body}");
    assert!(!body.contains("Orphan"), "{body}");
}

/// The shot `task-files-plan` shows the plan face as an answer leaves it: the file the model did
/// not place is unticked under "NOT PLACED", never ticked beside a button that leaves it out.
#[test]
fn the_plan_shot_leaves_the_file_not_placed_unticked_as_an_answer_does() {
    let dir = scratch("task-demo-plan");
    let text = pasta(&dir);
    let pdf = dir.join("menu.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n").expect("pdf");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::File, vec![text, pdf]);
    let s = a.task.as_mut().expect("the window is open");
    assert_eq!(s.files[1].kind, FileKind::Other);
    assert!(
        s.files[1].ticked,
        "File them links a PDF by name: ticked to start"
    );
    super::task::demo_plan(s);
    assert!(s.is_placed(0) && s.files[0].ticked, "the placed file");
    assert!(!s.is_placed(1), "the PDF is not placed");
    assert!(!s.files[1].ticked, "and is left out, unticked");
    assert_eq!(s.to_write(), vec![0]);
}

#[test]
fn a_rewrites_record_is_listed_shown_and_not_a_later_versions() {
    let dir = scratch("task-rewrite-listed");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_open(TaskKind::Rewrite, vec![text.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy it");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    apply_file_review(&mut a);
    let root = dir.join("library");
    let runs = runs::list(&root);
    let path = runs[0].path.clone();
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("record on disk"))
            .expect("record JSON");
    assert_eq!(stored["kind"], "rewrite");
    a.open_runs();
    assert_eq!(
        a.ui.runs.list.len(),
        1,
        "the rewrite is a run this build lists"
    );
    assert!(a.ui.runs.unread.is_empty(), "not a later version's record");
    assert_eq!(a.ui.runs.list[0].record.kind, runs::Kind::Rewrite);
    // Show the notes opens the file the run wrote.
    a.run_show(&path);
    assert_eq!(
        a.docs.active_doc().and_then(|d| d.path.clone()),
        Some(text.clone()),
        "the rewritten file is open"
    );
    a.run_undo_for_test(path);
    assert_eq!(
        std::fs::read_to_string(text).expect("restored from the listed record"),
        "# Pasta\n\nBoil it.\n"
    );
}

/// D-207: "AI task on this file…" is in a tab's menu, where the pointer names the file, and
/// opens the window with that tab's file, which need not be the one in front.
#[test]
fn task_on_this_file_from_a_tab_opens_the_window_with_that_tab_s_file() {
    use crate::commands::CommandId as C;
    use crate::ui::Act;
    let dir = scratch("task-this-file");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let other = dir.join("bread.md");
    std::fs::write(&other, "# Bread\n\nBake it.\n").expect("bread");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.open(&text);
    a.open(&other);
    let i = a
        .docs
        .tabs
        .iter()
        .position(|d| d.path.as_deref() == Some(text.as_path()))
        .expect("pasta's tab");
    assert_ne!(a.docs.active(), Some(i), "pasta is not the tab in front");
    let menu = crate::overlays::tab_menu(&a.docs, i, 0.0, 0.0);
    assert!(
        menu.items
            .iter()
            .any(|it| it.id == Act::TabCmd(C::AiTaskThisFile, i) && it.enabled),
        "the tab's menu has it"
    );
    a.tab_command(C::AiTaskThisFile, i);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.task, TaskKind::File, "it starts on File them");
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.files[0].path, text);
}

/// D-207: one command, "AI task…". The palette and the menus no longer list "AI task on this
/// file…", which read as a duplicate of it.
#[test]
fn there_is_one_ai_task_command_in_the_palette_and_the_menus() {
    use crate::commands::CommandId as C;
    use crate::ui::Act;
    let dir = scratch("task-one-command");
    let text = pasta(&dir);
    let mut a = app();
    a.open(&text);
    assert!(crate::palette::listed(C::AiTaskFiles, &a.docs));
    assert!(!crate::palette::listed(C::AiTaskThisFile, &a.docs));
    for menu in [
        crate::overlays::ai_menu(&a.docs, 0.0, 0.0, false),
        crate::overlays::library_menu(true, 0.0, 0.0, false),
    ] {
        assert!(
            !menu
                .items
                .iter()
                .any(|it| it.id == Act::Cmd(C::AiTaskThisFile)),
            "not in a menu bar menu"
        );
        let item = menu
            .items
            .iter()
            .find(|it| it.id == Act::Cmd(C::AiTaskFiles))
            .expect("AI task… is there");
        assert_eq!(item.label, "AI tas&k\u{2026}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// D-207: "Add…" opens a menu of the open tabs' files, the one in front first and said so,
/// those already in the window left out, then "Files…"; choosing a tab adds its file.
#[test]
fn the_add_menu_offers_the_tab_in_front_first_and_leaves_out_what_is_added() {
    use crate::task_ui::AddItem;
    let dir = scratch("task-add-menu");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let one = pasta(&dir);
    let two = dir.join("bread.md");
    std::fs::write(&two, "# Bread\n\nBake it.\n").expect("bread");
    let three = dir.join("soup.md");
    std::fs::write(&three, "# Soup\n\nStir it.\n").expect("soup");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.open(&one);
    a.open(&two);
    a.open(&three);
    a.command(crate::commands::CommandId::NewFile);
    // The untitled tab is in front now; bring soup back to the front.
    let soup = a
        .docs
        .tabs
        .iter()
        .position(|d| d.path.as_deref() == Some(three.as_path()))
        .expect("soup's tab");
    a.docs.activate(soup);
    a.task_open(TaskKind::Rewrite, vec![two.clone()]);
    a.task_act(Hit::AddFiles);
    let s = a.task.as_ref().expect("the window is open");
    assert!(s.add_open, "the menu is open");
    let labels: Vec<String> = s.add_items.iter().map(AddItem::label).collect();
    assert_eq!(
        labels,
        vec![
            "soup.md \u{b7} in front".to_string(),
            "pasta.md".to_string(),
            "Files\u{2026}".to_string(),
        ],
        "the tab in front first; bread is in the window already; the untitled tab has no file"
    );
    a.task_act(Hit::AddItem(1));
    let s = a.task.as_ref().expect("the window is open");
    assert!(!s.add_open, "choosing closes the menu");
    let paths: Vec<&Path> = s.files.iter().map(|f| f.path.as_path()).collect();
    assert_eq!(paths, vec![two.as_path(), one.as_path()]);
    // Escape closes the menu and leaves the window open.
    a.task_act(Hit::AddFiles);
    escape(&mut a);
    let s = a.task.as_ref().expect("the window stays open");
    assert!(!s.add_open);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- audit 4 ----------------------------------------------------------------------------------

fn instruct(a: &mut App, text: &str) {
    if let Some(s) = a.task.as_mut() {
        s.instruction.set_text(text);
    }
}

fn escape(a: &mut App) {
    a.key_pressed(crate::keys::Key::Name(KeyName::Escape), None);
}

/// What the window said, or a toast when it is closed: a message about what was done in the
/// window is said in it while it is open (the hand-driven run, finding 7).
fn said(a: &App) -> String {
    a.task
        .as_ref()
        .and_then(|s| s.notice.clone())
        .unwrap_or_else(|| a.docs.toast(Instant::now()).unwrap_or_default().to_string())
}

/// Audit 4, B3: Discard leaves the file as it was and the run asks for the next file, not for
/// the same one again. (Copy result goes the same way, through `task_review_left`; it is not
/// run here because it takes the clipboard.)
#[test]
fn discard_leaves_the_file_and_the_run_asks_for_the_next() {
    let (mut a, dir) = ai_open("task-discard", TaskKind::Rewrite, Vec::new());
    let one = pasta(&dir);
    let two = dir.join("bread.md");
    // Keep the ahead request pending so Discard has to promote it, regardless of how
    // many engine events the first wake collects.
    std::fs::write(&two, "# Bread\n\nAHEADHANG\n").expect("bread");
    a.task_add_paths(vec![one.clone(), two]);
    instruct(&mut a, "Tidy them");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    a.task_review_discard();
    assert!(a.ai.panel.is_none());
    let s = a.task.as_ref().expect("the window stays");
    assert!(!s.files[0].ticked && !s.files[0].done, "left as it was");
    assert_eq!(
        s.asking.as_ref().map(|q| q.index),
        Some(1),
        "the request out is for the second file"
    );
    assert_eq!(a.task_sent.requests, 2);
    assert_eq!(
        std::fs::read_to_string(&one).expect("pasta"),
        "# Pasta\n\nBoil it.\n"
    );
}

/// Audit 4, B4: a review kept from a window since closed, applied from another window, writes
/// its own file under a record of its own. The other window's files are not touched and nothing
/// is sent from it.
#[test]
fn a_review_kept_from_a_closed_window_writes_its_file_and_sends_nothing() {
    let (mut a, dir) = ai_open("task-kept-other", TaskKind::Rewrite, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    escape(&mut a);
    assert!(
        a.ai.panel.is_none() && a.ai.kept.is_some(),
        "the review is kept"
    );
    a.task_close();
    let b = dir.join("b.md");
    let c = dir.join("c.md");
    std::fs::write(&b, "# B\n\nprivate b\n").expect("b");
    std::fs::write(&c, "# C\n\nprivate c\n").expect("c");
    a.task_open(TaskKind::File, vec![b, c]);
    a.ai_show_kept();
    assert!(matches!(a.ai.panel, Some(Panel::Review(_))));
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&text).expect("written"), "# Done\n");
    assert!(a.ai.panel.is_none());
    let s = a.task.as_ref().expect("the File them window stays");
    assert_eq!(s.task, TaskKind::File);
    assert!(
        s.files.iter().all(|f| f.ticked && !f.done),
        "its files are as they were"
    );
    assert!(s.asking.is_none(), "nothing is sent from it");
    assert_eq!(a.task_sent.requests, 0);
    let runs = runs::list(&dir.join("library"));
    assert_eq!(runs.len(), 1, "a record of its own");
    assert_eq!(runs[0].record.originals.len(), 1);
    assert_eq!(runs[0].record.state, runs::State::Done);
    assert!(
        a.task_record.is_none(),
        "the window's record is not that one"
    );
}

/// Audit 4, B5: while a request is out, a click on the task switch is refused; and the answer
/// is read as the task that asked, whatever the window shows.
#[test]
fn a_request_out_keeps_its_task_and_its_answer_is_read_as_that_task() {
    let (mut a, dir) = ai_open("task-switch", TaskKind::File, Vec::new());
    let picture = dir.join("lasagne.jpg");
    std::fs::write(&picture, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture");
    a.task_add_paths(vec![pasta(&dir), picture]);
    with_group(&mut a, "Recipes");
    instruct(&mut a, "TASKFILE: by dish");
    if let Some(s) = a.task.as_mut() {
        s.files[1].ticked = true;
    }
    a.task_run();
    assert!(a.task.as_ref().expect("open").asking.is_some());
    a.compose();
    let at = a.task.as_ref().and_then(|s| {
        s.hits
            .iter()
            .find(|(h, _)| *h == Hit::Kind(TaskKind::Rewrite))
            .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
    });
    let (x, y) = at.expect("the switch is drawn");
    a.ui.mouse = (x, y);
    a.task_press();
    a.task_release();
    assert_eq!(
        a.task.as_ref().expect("open").task,
        TaskKind::File,
        "the click is refused"
    );
    // A window that shows another task still reads the filing it asked for as a filing.
    if let Some(s) = a.task.as_mut() {
        s.task = TaskKind::Rewrite;
    }
    // Waited for until the answer is taken, whatever it was read as, so a wrong reading fails at
    // its own assertion and not by the wait running out.
    wait(&mut a, |a| {
        a.task.as_ref().is_some_and(|s| s.asking.is_none())
    });
    assert!(a.ai.panel.is_none(), "no review of the filing's JSON");
    let s = a.task.as_ref().expect("open");
    assert!(s.planned, "the filing is planned");
    assert!(s.asking.is_none());
    assert_eq!(s.files[0].title.as_deref(), Some("Pasta"));
}

/// Audit 4, B7: a Rewrite window parked by "Show what is sent" comes back as Rewrite them,
/// whichever command brings it back.
#[test]
fn a_parked_rewrite_window_comes_back_as_rewrite_them() {
    let (mut a, dir) = ai_open("task-park-rewrite", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy it");
    a.task_show_sent();
    assert!(a.task_parked.is_some());
    a.task_open(TaskKind::File, Vec::new());
    let s = a.task.as_ref().expect("back");
    assert_eq!(s.task, TaskKind::Rewrite);
    assert_eq!(s.instruction.text(), "Tidy it");
}

/// Audit 4, B10: Run on the window shows the review Escape kept, as the command that would
/// cannot be reached while the window is open; and Run again on a file's review whose window is
/// closed keeps the review and says why.
#[test]
fn run_shows_the_kept_review_and_run_again_without_its_window_keeps_it() {
    let (mut a, dir) = ai_open("task-kept-run", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    escape(&mut a);
    assert!(a.ai.panel.is_none() && a.ai.kept.is_some());
    a.task_run();
    assert!(
        matches!(a.ai.panel, Some(Panel::Review(_))),
        "Run shows the kept review"
    );
    assert!(a.ai.kept.is_none());
    assert_eq!(a.task_sent.requests, 1, "and sends nothing more");
    escape(&mut a);
    a.task_close();
    a.ai_show_kept();
    a.task_review_again();
    assert!(
        matches!(a.ai.panel, Some(Panel::Review(_))),
        "the review stays, with its result"
    );
    assert!(said(&a).contains("is closed"), "{}", said(&a));
}

/// Audit 4, B12: the file is read again when its request is made, so an edit made after it was
/// added is what is sent and its review can be applied; a file that is no longer UTF-8 text is
/// not sent at all.
#[test]
fn a_file_edited_after_it_was_added_is_sent_as_it_is_now() {
    let (mut a, dir) = ai_open("task-fresh", TaskKind::Rewrite, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    std::fs::write(&text, "# Pasta\n\nBoil it well.\n").expect("edited");
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    let Some(Panel::Review(rv)) = &a.ai.panel else {
        panic!("a review");
    };
    assert_eq!(rv.original, "# Pasta\n\nBoil it well.\n");
    assert!(rv.blocked.is_none(), "{:?}", rv.blocked);
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&text).expect("written"), "# Done\n");
    // Another window, on a file that stops being UTF-8 after it was added.
    let other = dir.join("other.md");
    std::fs::write(&other, "# Other\n\nete\n").expect("other");
    a.task_open(TaskKind::Rewrite, vec![other.clone()]);
    std::fs::write(&other, b"# Other\n\n\xE9t\xE9\n").expect("Latin-1");
    instruct(&mut a, "Tidy it");
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert!(s.asking.is_none(), "nothing is sent");
    assert_eq!(a.task_sent.requests, 0);
    assert_eq!(
        s.blocked.as_deref(),
        Some("other.md: not UTF-8: save it as UTF-8 first. Nothing was sent.")
    );
}

/// Audit 4, B14: Rewrite them with nothing in the instruction box sends nothing and says why.
#[test]
fn rewrite_them_with_no_instruction_sends_nothing_and_says_why() {
    let (mut a, dir) = ai_open("task-no-instruction", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "   ");
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert!(s.asking.is_none());
    assert_eq!(
        s.blocked.as_deref(),
        Some(crate::task_ui::REWRITE_NEEDS_INSTRUCTION)
    );
    assert_eq!(
        s.blocked.as_deref(),
        Some("Edit each needs an instruction: type one, or pick a saved prompt.")
    );
    assert_eq!(a.task_sent.requests, 0);
}

/// Audit 4, B2: a run whose originals pass what one record holds goes on in a second record, so
/// every record can be read back and undone; the end of the run counts the files of both.
#[test]
fn a_rewrite_run_past_what_one_record_holds_goes_on_in_a_second_record() {
    let dir = scratch("task-record-full");
    let lib = dir.join("library");
    std::fs::create_dir_all(&lib).expect("library");
    // A quote is two bytes in a record, so each original takes twice its size there.
    let line = format!("{}\n", "\"".repeat(99));
    let body = |name: &str| format!("# {name}\n\n{}", line.repeat(1900));
    let file_of = |path: &Path, before: String| runs::RewriteFile {
        path: path.to_path_buf(),
        before,
        after: "# Done\n".to_string(),
        bom: false,
    };
    let last = dir.join("last.md");
    std::fs::write(&last, body("Last")).expect("last");
    // The window's record is filled with other files' originals, until this one would not fit.
    let first = dir.join("f0.md");
    std::fs::write(&first, body("F0")).expect("f0");
    let (record_path, mut record) =
        runs::start_rewrite(&lib, "Tidy it", None, &first).expect("a record");
    let mut fillers = 0;
    while runs::rewrite_fits(&record, &lib, &file_of(&last, body("Last"))) {
        let p = dir.join(format!("f{fillers}.md"));
        std::fs::write(&p, body("F")).expect("filler");
        super::task::write_rewrite_record(&record_path, &mut record, &lib, &file_of(&p, body("F")))
            .expect("a filler is rewritten");
        fillers += 1;
    }
    assert!(fillers > 1, "{fillers}");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.task_open(TaskKind::Rewrite, vec![last.clone()]);
    a.task_record = Some((record_path, record));
    instruct(&mut a, "Tidy it");
    if let Some(s) = a.task.as_mut() {
        assert!(s.files[0].text.is_some(), "the file can be rewritten");
        s.asking = Some(crate::task_ui::Asking {
            request: 0,
            task: TaskKind::Rewrite,
            what: String::new(),
            chars: 0,
            index: 0,
            prompt: String::new(),
            batch: vec![0],
        });
    }
    a.task_done("# Done\n");
    assert!(matches!(a.ai.panel, Some(Panel::Review(_))));
    apply_file_review(&mut a);
    // Compared as a yes or no: the file is 380 KB of quotes, too long to print when it fails.
    let written = std::fs::read_to_string(&last).expect("written") == "# Done\n";
    assert!(
        written,
        "not written: {:?}",
        a.ai.review().map(|rv| rv.blocked.clone())
    );
    assert!(a.task.is_none(), "the run is over");
    let listed = runs::list(&lib);
    assert_eq!(listed.len(), 2, "two records, each read back");
    let originals: usize = listed.iter().map(|r| r.record.originals.len()).sum();
    assert_eq!(originals, fillers + 1);
    let states: Vec<_> = listed.iter().map(|r| (&r.path, r.record.state)).collect();
    assert!(
        states.iter().all(|(_, state)| *state == runs::State::Done),
        "{states:?}: {}",
        said(&a)
    );
    assert_eq!(
        said(&a),
        format!("{} files rewritten. Undo is in AI runs.", fillers + 1)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, B6: a file that could not be written leaves no record behind when the run ends,
/// and nothing beside the file.
#[test]
fn a_rewrite_that_could_not_be_written_leaves_no_record_when_the_run_ends() {
    let (mut a, dir) = ai_open("task-read-only", TaskKind::Rewrite, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    let mut perms = std::fs::metadata(&text).expect("meta").permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&text, perms.clone()).expect("read-only");
    a.task_review_apply();
    let blocked = a.ai.review().and_then(|rv| rv.blocked.clone());
    assert!(blocked.is_some(), "the review says why");
    assert_eq!(
        std::fs::read_to_string(&text).expect("unchanged"),
        "# Pasta\n\nBoil it.\n"
    );
    a.task_review_discard();
    assert!(a.task.is_none(), "the run is over");
    assert!(
        runs::list(&dir.join("library")).is_empty(),
        "no record of a file that was not rewritten"
    );
    let left: Vec<String> = std::fs::read_dir(&dir)
        .expect("the folder")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp") || n.ends_with(".part"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    let _ = std::fs::set_permissions(&text, perms);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, RB3: "Add N to the library" writes the group's file through a temporary of its own.
/// A file of the owner's called `Recipes.md.tmp` beside it is not truncated or renamed away, and
/// only the toolkit's run metadata is left beside those two files.
#[test]
fn file_them_leaves_a_tmp_file_of_the_owners_beside_the_group_file_alone() {
    let (mut a, dir) = open("task-tmp", TaskKind::File, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    with_group(&mut a, "Recipes");
    let library = dir.join("library");
    let group = library.join("Recipes.md");
    assert!(group.is_file(), "the group's file is made");
    let theirs = library.join("Recipes.md.tmp");
    std::fs::write(&theirs, "the owner's own notes\n").expect("theirs");
    link_them(&mut a);
    a.task_run();
    assert!(a.task.as_ref().expect("open").planned);
    a.task_file_write();
    assert!(a.task.is_none(), "the links are in");
    let body = std::fs::read_to_string(&group).expect("the group's file");
    assert!(body.contains("[Pasta]"), "{body}");
    assert_eq!(
        std::fs::read_to_string(&theirs).expect("still there"),
        "the owner's own notes\n"
    );
    let mut names: Vec<String> = std::fs::read_dir(&library)
        .expect("the library")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".json") && n != ".runs")
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ".library.lock",
            ".run-locks",
            "Recipes.md",
            "Recipes.md.tmp"
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A trip of eleven lines: the stand-in engine's split answer (lines 5 to 11) fits it.
fn trip(dir: &Path, name: &str, city: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(
        &p,
        format!("# {city}\n\nintro\n\n## Old town\n\nthe lanes\n\n## Hills\n\nthe view\n"),
    )
    .expect("trip");
    p
}

/// The plan screen in front was cut by the AI.
fn cut_by_ai(a: &App) -> bool {
    a.plan.as_ref().expect("a plan screen").ai_cut.is_some()
}

/// Audit 4, B11: in Split them, a split asked on one file's card and still out when that plan is
/// written stops there. The next file's card opens with its own plan, and the first file's answer
/// never becomes it.
#[test]
fn a_split_out_when_a_files_plan_is_written_never_reaches_the_next_files_plan() {
    let (mut a, dir) = ai_open("task-split-out", TaskKind::Split, Vec::new());
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let nara = trip(&dir, "nara.md", "Nara");
    a.task_add_paths(vec![kyoto, nara]);
    with_group(&mut a, "Trips");
    a.task_run();
    assert!(a.plan.is_some(), "kyoto.md's plan");
    assert!(a.ai.split.is_none(), "an empty box asks nothing");
    // The card's own "Ask the AI…", then Write before the answer is taken.
    a.split_start(crate::ai::Spec {
        title: "Split".into(),
        instruction: "SPLITOK one note".into(),
    });
    assert!(a.ai.split.is_some(), "the split is out");
    a.plan_write();
    let screen = a.plan.as_ref().expect("nara.md's plan opens");
    assert_eq!(screen.source.name, "nara.md");
    assert!(
        a.ai.split.is_none(),
        "the split for kyoto.md stopped with its plan"
    );
    assert!(a.docs.ai_status.is_none(), "{:?}", a.docs.ai_status);
    // Whatever the engine still sends is not read.
    let until = Instant::now() + Duration::from_millis(400);
    while Instant::now() < until {
        a.ai_wake();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!cut_by_ai(&a), "nara.md's plan is its own");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Audit 4, B11: a split's answer goes only to the plan screen it was asked for. A plan written
/// while its split was out, and another document's plan opened after it, takes nothing of the
/// answer; the same answer on the screen that asked becomes its plan.
#[test]
fn a_split_answer_is_read_only_on_the_plan_it_was_asked_for() {
    engine();
    let dir = scratch("task-split-tag");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let nara = trip(&dir, "nara.md", "Nara");
    super::files_tests::open_now(&mut a, &kyoto);
    assert!(a.plan_open_active());
    let spec = crate::ai::Spec {
        title: "Split".into(),
        instruction: "SPLITOK one note".into(),
    };
    a.split_start(spec.clone());
    assert!(a.ai.split.is_some(), "the split is out");
    a.plan_write();
    assert!(a.plan.is_none(), "kyoto.md's plan is written");
    super::files_tests::open_now(&mut a, &nara);
    assert!(a.plan_open_active(), "nara.md's plan");
    wait(&mut a, |a| a.ai.split.is_none());
    assert!(!cut_by_ai(&a), "kyoto.md's answer is not nara.md's plan");
    assert_eq!(
        a.plan.as_ref().expect("open").plan.notes().len(),
        2,
        "nara.md is cut at its headings"
    );
    // Asked here, the same answer is this plan's.
    a.split_start(spec);
    wait(&mut a, |a| a.ai.split.is_none());
    assert!(cut_by_ai(&a), "the answer to nara.md's own request");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of the audit 4 fixes, T2: the guard itself, `split_asked_here`. Every way a plan
/// leaves the screen stops its split first, so no window path reaches it today; here the split
/// asked for one document is kept out of the window's reach while another document's plan opens,
/// then answered. That plan takes nothing of it: not the answer, not the failure.
#[test]
fn a_split_asked_for_another_document_gives_this_plan_nothing() {
    engine();
    let dir = scratch("task-split-guard");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    for (tag, instruction) in [("answer", "SPLITOK one note"), ("failure", "FAILPLEASE")] {
        let kyoto = trip(&dir, &format!("kyoto-{tag}.md"), "Kyoto");
        let nara = trip(&dir, &format!("nara-{tag}.md"), "Nara");
        super::files_tests::open_now(&mut a, &kyoto);
        assert!(a.plan_open_active(), "kyoto's plan ({tag})");
        a.split_start(crate::ai::Spec {
            title: "Split".into(),
            instruction: instruction.into(),
        });
        let run = a.ai.split.take().expect("the split is out");
        a.plan = None;
        super::files_tests::open_now(&mut a, &nara);
        assert!(a.plan_open_active(), "nara's plan ({tag})");
        a.ai.split = Some(run);
        wait(&mut a, |a| a.ai.split.is_none());
        let screen = a.plan.as_ref().expect("nara's plan stays");
        assert_eq!(screen.source.name, format!("nara-{tag}.md"));
        assert!(screen.ai_cut.is_none(), "kyoto's {tag} is not nara's plan");
        assert!(
            screen.ai_notice.is_none(),
            "kyoto's {tag} is not said on nara's plan"
        );
        assert_eq!(screen.plan.notes().len(), 2, "nara is cut at its headings");
        a.plan = None;
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A File them window over `group`, an existing library file, with pasta.md placed in it.
fn file_them_into(tag: &str, group_text: &[u8]) -> (App, PathBuf, PathBuf) {
    let dir = scratch(tag);
    let lib = dir.join("library");
    std::fs::create_dir_all(&lib).expect("library");
    let group = lib.join("Recipes.md");
    std::fs::write(&group, group_text).expect("group");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.library_rows();
    (a, dir, group)
}

fn file_pasta(a: &mut App, dir: &Path) {
    a.task_open(TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(dir)]);
    if let Some(s) = a.task.as_mut() {
        // The UTF-16 group is named "Recipes é".
        let at = s.groups.iter().position(|g| g.name.starts_with("Recipes"));
        s.dest = DestChoice::Group(at.expect("the group is offered"));
    }
    a.task_run();
    assert_eq!(a.task.as_ref().map(|s| s.planned), Some(true));
    a.task_file_write();
}

/// Review of the audit 4 fixes, W1: "File them" is refused while the group's library file is
/// open in a tab with changes not saved, as every library write is. The file is not written,
/// the window stays for the owner to save and add again, and the toast says why.
#[test]
fn file_them_is_refused_while_the_group_file_has_unsaved_changes() {
    let before = b"# Recipes\nhome: Recipes\n";
    let (mut a, dir, group) = file_them_into("task-file-unsaved", before);
    super::files_tests::open_now(&mut a, &group);
    super::files_tests::type_text(&mut a, "x");
    assert!(a.docs.active_doc().is_some_and(|d| d.modified()));
    file_pasta(&mut a, &dir);
    assert_eq!(std::fs::read(&group).expect("the group"), before);
    assert!(a.task.is_some(), "the window stays");
    let said = said(&a);
    assert!(
        said.contains("Recipes.md") && said.contains("not saved"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// W1, the reading: a group file with a byte order mark keeps it, and one in UTF-16 is refused
/// and left as it was, as the pane's own writers treat them.
#[test]
fn file_them_keeps_a_byte_order_mark_and_refuses_a_utf16_file() {
    let (mut a, dir, group) = file_them_into(
        "task-file-bom",
        "\u{FEFF}# Recipes\nhome: Recipes\n".as_bytes(),
    );
    file_pasta(&mut a, &dir);
    let bytes = std::fs::read(&group).expect("the group");
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "{bytes:?}");
    assert!(
        !bytes[3..].starts_with(&[0xEF, 0xBB, 0xBF]),
        "one mark, not two"
    );
    assert!(
        String::from_utf8_lossy(&bytes).contains("[Pasta]"),
        "{bytes:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let mut utf16 = vec![0xFF, 0xFE];
    for u in "# Recipes \u{e9}\nhome: Recipes\n".encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    let (mut a, dir, group) = file_them_into("task-file-utf16", &utf16);
    file_pasta(&mut a, &dir);
    assert_eq!(std::fs::read(&group).expect("the group"), utf16);
    let said = said(&a);
    // Refused as every library writer refuses it, in its words.
    assert!(said.contains("is not UTF-8 text"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// File them leaves a record of kind links, and "AI runs…" undoes it: the group's file back to
/// the byte, and the files it linked untouched (the pictures plan, section 14).
#[test]
fn file_them_leaves_a_record_that_undoes_its_links() {
    let (mut a, dir) = open("task-record", TaskKind::File, Vec::new());
    let text = pasta(&dir);
    let pdf = dir.join("menu.pdf");
    std::fs::write(&pdf, "%PDF-1.4\n").expect("pdf");
    a.task_add_paths(vec![text.clone(), pdf.clone()]);
    with_group(&mut a, "Recipes");
    let group = dir.join("library").join("Recipes.md");
    let before = std::fs::read_to_string(&group).expect("the group's file");
    link_them(&mut a);
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the links are in");
    let body = std::fs::read_to_string(&group).expect("the group's file");
    assert!(
        body.contains("[Pasta]") && body.contains("[menu]"),
        "{body}"
    );
    let library = a.library_dir().expect("the library");
    let (list, _) = mdedit_core::runs::list_all(&library);
    assert_eq!(list.len(), 1, "one record");
    let record = &list[0];
    assert_eq!(record.record.kind, mdedit_core::runs::Kind::Links);
    assert_eq!(record.record.notes.len(), 2);
    assert!(record.record.notes.iter().all(|n| !n.created));
    a.run_undo_for_test(record.path.clone());
    assert_eq!(
        std::fs::read_to_string(&group).expect("the group's file"),
        before,
        "the group's file is given back to the byte"
    );
    assert_eq!(
        std::fs::read_to_string(&text).expect("pasta"),
        "# Pasta\n\nBoil it.\n"
    );
    assert_eq!(std::fs::read_to_string(&pdf).expect("pdf"), "%PDF-1.4\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures plan 4.4: a rewrite applied to a file open in a tab shows the new text there at
/// once, with nothing to save.
#[test]
fn a_rewrite_applied_reloads_the_tab_that_holds_the_file() {
    let dir = scratch("task-rewrite-tab");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let text = pasta(&dir);
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    let tab = super::files_tests::open_now(&mut a, &text);
    a.task_open(TaskKind::Rewrite, vec![text.clone()]);
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    engine();
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("Tidy it");
    }
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    apply_file_review(&mut a);
    assert_eq!(std::fs::read_to_string(&text).expect("written"), "# Done\n");
    let shown = |a: &App| {
        a.docs.tabs[tab]
            .ready()
            .map(|r| r.buffer.rope().to_string())
            .unwrap_or_default()
    };
    let until = Instant::now() + std::time::Duration::from_secs(10);
    while shown(&a) != "# Done\n" && Instant::now() < until {
        a.docs.wait_load(until, None, false);
    }
    assert_eq!(shown(&a), "# Done\n", "the tab shows the new text");
    assert!(!a.docs.tabs[tab].has_changes(), "nothing to save");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures plan 4.4: after File them the Notes pane shows the group, its cursor on the first
/// line the run added; no tab opens, since the files were not changed.
#[test]
fn file_them_puts_the_notes_pane_on_the_first_new_line() {
    let (mut a, dir) = open("task-file-pane", TaskKind::File, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    with_group(&mut a, "Recipes");
    let tabs = a.docs.tabs.len();
    link_them(&mut a);
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the links are in");
    assert!(a.ui.panes.files && a.ui.library.on, "the Notes pane shows");
    let cur = a.ui.library.cur.expect("a row has the cursor");
    match &a.ui.library.rows[cur].kind {
        crate::library_pane::Kind::Note { path, .. } => {
            assert!(mdshared_app::paths::same_path(path, &text), "{path:?}")
        }
        other => panic!("the cursor is on {other:?}"),
    }
    assert_eq!(a.docs.tabs.len(), tabs, "no tab opened");
    let _ = std::fs::remove_dir_all(&dir);
}

/// D-203: the window's limits are the settings': files in a rewrite run, the largest file a
/// rewrite sends, and files in one filing request.
#[test]
fn the_window_takes_its_limits_from_the_settings() {
    let dir = scratch("task-limits");
    std::fs::create_dir_all(dir.join("library")).expect("library");
    let mut paths = Vec::new();
    for i in 0..5 {
        let p = dir.join(format!("n{i}.md"));
        std::fs::write(&p, format!("# N{i}\n")).expect("note");
        paths.push(p);
    }
    let big = dir.join("big.md");
    std::fs::write(&big, "x".repeat(12_000)).expect("big");
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.docs.prefs.ai_rewrite_files = 3;
    a.docs.prefs.ai_rewrite_kb = 10;
    a.docs.prefs.ai_task_batch = 2;
    let mut all = paths.clone();
    all.push(big.clone());
    a.task_open(TaskKind::Rewrite, all);
    let s = a.task.as_ref().expect("the window is open");
    let ticked = s
        .files
        .iter()
        .filter(|f| f.takes_part(TaskKind::Rewrite))
        .count();
    assert_eq!(ticked, 3, "three files a run");
    assert_eq!(
        s.files[3].reason_for(TaskKind::Rewrite).as_deref(),
        Some("only 3 files a run")
    );
    let big_row = s.files.iter().find(|f| f.path == big).expect("big's row");
    assert_eq!(
        big_row.reason_for(TaskKind::Rewrite).as_deref(),
        Some("too long for one request: 12 KB of 10 KB")
    );
    // File them: six files, two to a request.
    a.task_act(Hit::Kind(TaskKind::File));
    let s = a.task.as_mut().expect("the window is open");
    s.ai_on = true;
    assert!(s.summary().contains("in 3 requests"), "{}", s.summary());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- THE FILES: Copy them in (pictures plan 4.3, phase C1, D-209) ------------------------------

/// A Markdown file outside the library, with a picture it shows from its own folder.
fn trip_with_picture(dir: &Path) -> PathBuf {
    let desk = dir.join("desk");
    std::fs::create_dir_all(desk.join("img")).expect("desk");
    let md = desk.join("trip.md");
    std::fs::write(&md, "# Trip\n\n![Beach](img/beach.png)\n").expect("trip");
    std::fs::write(desk.join("img").join("beach.png"), b"\x89PNG beach").expect("beach");
    md
}

/// By default File them copies the files in: the line leads to the copy in the group's folder,
/// the picture it shows goes beside it, the original is left as it was, and the run is a run of
/// copies that AI runs… can undo.
#[test]
fn file_them_copies_the_files_in_by_default_and_the_line_leads_to_the_copy() {
    let (mut a, dir) = open("task-copy", TaskKind::File, Vec::new());
    assert_eq!(
        a.task.as_ref().map(|s| s.files_go),
        Some(mdedit_core::prefs::FilesGo::Copy)
    );
    let md = trip_with_picture(&dir);
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the copies and the line are in");
    let library = dir.join("library");
    let body = std::fs::read_to_string(library.join("Trips.md")).expect("the group file");
    let lib = mdshared_app::library::parse(&body, &library);
    assert_eq!(lib.entries.len(), 1, "{body}");
    let copy = lib.entries[0].path.clone();
    assert!(
        copy.starts_with(&library) && !crate::library_pane::same_note(&copy, &md),
        "the line leads to the copy: {body}"
    );
    assert_eq!(
        std::fs::read_to_string(&copy).expect("the copy"),
        "# Trip\n\n![Beach](img/beach.png)\n"
    );
    let beside = copy
        .parent()
        .expect("its folder")
        .join("img")
        .join("beach.png");
    assert_eq!(
        std::fs::read(&beside).expect("the picture"),
        b"\x89PNG beach"
    );
    assert_eq!(
        std::fs::read_to_string(&md).expect("the original"),
        "# Trip\n\n![Beach](img/beach.png)\n"
    );
    let runs: Vec<String> = std::fs::read_dir(library.join(".runs"))
        .expect("the record")
        .filter_map(|e| e.ok())
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .collect();
    assert!(
        runs.iter().any(|r| r.contains("\"kind\": \"copies\"")),
        "{runs:?}"
    );
    assert!(
        said(&a).contains("copied in with 1 picture"),
        "{}",
        said(&a)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// THE FILES is remembered once changed, and a window opened later starts on it.
#[test]
fn the_files_switch_is_remembered() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-files-go", TaskKind::File, Vec::new());
    a.task_act(Hit::FilesGo(FilesGo::Link));
    assert_eq!(a.task.as_ref().map(|s| s.files_go), Some(FilesGo::Link));
    assert_eq!(a.docs.prefs.ai_files, FilesGo::Link);
    a.task_close();
    a.task_open(TaskKind::File, Vec::new());
    assert_eq!(a.task.as_ref().map(|s| s.files_go), Some(FilesGo::Link));
    let _ = std::fs::remove_dir_all(&dir);
}

/// On the plan face a row says what THE FILES does to it: copied in, or linked where it is when
/// it is inside the library's folder already; nothing when the files are linked.
#[test]
fn a_row_says_whether_its_file_is_copied_in_or_linked_where_it_is() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-copy-note", TaskKind::File, Vec::new());
    let outside = pasta(&dir);
    let inside = dir.join("library").join("Old").join("kept.md");
    std::fs::create_dir_all(inside.parent().expect("folder")).expect("folder");
    std::fs::write(&inside, "# Kept\n").expect("kept");
    a.task_add_paths(vec![outside, inside]);
    let s = a.task.as_mut().expect("open");
    assert_eq!(s.copy_note(0), Some("copied in"));
    assert_eq!(
        s.copy_note(1),
        Some("linked where it is: already inside the library's folder")
    );
    s.files_go = FilesGo::Link;
    assert_eq!(s.copy_note(0), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// When the library's line cannot be written, the copies made for it are taken away again.
#[test]
fn a_refused_line_takes_the_copies_away_again() {
    let before = b"# Recipes\nhome: Recipes\n";
    let (mut a, dir, group) = file_them_into("task-copy-refused", before);
    super::files_tests::open_now(&mut a, &group);
    super::files_tests::type_text(&mut a, "x");
    file_pasta(&mut a, &dir);
    assert_eq!(std::fs::read(&group).expect("the group"), before);
    let copy = dir.join("library").join("Recipes").join("pasta.md");
    assert!(!copy.exists(), "the copy is taken away");
    assert!(
        !dir.join("library").join("Recipes").exists(),
        "and its folder"
    );
    assert!(dir.join("pasta.md").is_file(), "the original stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of phase E, 5: with more tabs than the card has room for, the Add menu lists as many
/// as fit, the one in front first, and "Files…" is its last line, inside the window.
#[test]
fn the_add_menu_keeps_files_on_screen_with_many_tabs() {
    let (mut a, dir) = open("task-add-many", TaskKind::File, Vec::new());
    for i in 0..40 {
        let p = dir.join(format!("t{i}.txt"));
        std::fs::write(&p, "x\n").expect("a tab's file");
        super::files_tests::open_now(&mut a, &p);
    }
    if let Some(s) = a.task.as_mut() {
        s.win = (1280.0, 800.0);
    }
    a.task_add_menu();
    let s = a.task.as_ref().expect("open");
    assert!(matches!(
        s.add_items.last(),
        Some(crate::task_ui::AddItem::Files)
    ));
    assert!(
        matches!(
            s.add_items.first(),
            Some(crate::task_ui::AddItem::Tab { front: true, .. })
        ),
        "the one in front first"
    );
    let lines = crate::task_ui::add_menu_lines(1280.0, 800.0);
    assert!(lines < 41, "{lines}");
    assert_eq!(s.add_items.len(), lines);
    let card = crate::task_ui::card(1280.0, 800.0);
    let bottom = card.y + 53.0 + 4.0 + crate::task_ui::ADD_ROW_H * lines as f32;
    assert!(bottom <= card.bottom(), "{bottom} {card:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of phase F, 7: "Show the notes" on a run of File them opens its first file as a click
/// on its line does: a PDF with its own program, never as text in a tab.
#[test]
fn show_the_notes_of_a_filing_hands_a_pdf_to_the_system() {
    let (mut a, dir) = open("task-show-pdf", TaskKind::File, Vec::new());
    let pdf = dir.join("menu.pdf");
    std::fs::write(
        &pdf,
        "%PDF-1.4
",
    )
    .expect("pdf");
    a.task_add_paths(vec![pdf.clone()]);
    with_group(&mut a, "Recipes");
    link_them(&mut a);
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the line is in");
    let runs = runs::list(&dir.join("library"));
    let path = runs[0].path.clone();
    let tabs = a.docs.tabs.len();
    let _ = super::library::handed_to_system();
    a.open_runs();
    a.run_show(&path);
    assert_eq!(
        super::library::handed_to_system(),
        vec![("open", pdf.clone())]
    );
    assert_eq!(a.docs.tabs.len(), tabs, "no tab of its bytes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of phase O, 8: a window parked with a file too long to rewrite, brought back after the
/// largest rewrite was raised, reads the file again: it takes part, not "not UTF-8".
#[test]
fn a_parked_window_reads_a_long_file_again_when_the_limit_is_raised() {
    let (mut a, dir) = ai_open("task-park-limit", TaskKind::Rewrite, Vec::new());
    a.docs.prefs.ai_rewrite_kb = 10;
    if let Some(s) = a.task.as_mut() {
        s.limits = crate::task_ui::Limits::of(&a.docs.prefs);
    }
    let long = dir.join("long.md");
    std::fs::write(&long, "# Long\n\n".to_string() + &"word ".repeat(4000)).expect("long");
    a.task_add_paths(vec![long]);
    let reason = |a: &App| {
        a.task
            .as_ref()
            .and_then(|s| s.files[0].reason_for(TaskKind::Rewrite))
    };
    assert!(
        reason(&a).is_some_and(|r| r.contains("too long")),
        "{:?}",
        reason(&a)
    );
    a.task_parked = a.task.take();
    a.docs.prefs.ai_rewrite_kb = 500;
    a.task_open(TaskKind::Rewrite, Vec::new());
    assert_eq!(reason(&a), None, "it takes part now");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review of phase O, 9: "Files per filing request" is what File them sends in each request,
/// and what "Show what is sent" shows: five files at two a request are three requests.
#[test]
fn file_them_sends_as_many_files_a_request_as_the_setting_says() {
    let (mut a, dir) = ai_open("task-batch", TaskKind::File, Vec::new());
    a.docs.prefs.ai_task_batch = 2;
    let mut paths = Vec::new();
    for i in 0..5 {
        let p = dir.join(format!("n{i}.md"));
        std::fs::write(
            &p,
            format!(
                "# N{i}
"
            ),
        )
        .expect("note");
        paths.push(p);
    }
    a.task_close();
    a.task_open(TaskKind::File, paths);
    with_group(&mut a, "Recipes");
    if let Some(s) = a.task.as_mut() {
        s.ai_on = true;
        s.instruction.set_text("TASKFILE: by dish");
    }
    let shown = a.task_request_text().unwrap_or_default();
    assert!(shown.contains("REQUEST 1 of 3"), "{shown}");
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.batch_queue.len(), 3, "{:?}", s.batch_queue);
    assert_eq!(s.batch_queue[0].len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

fn finish_split_jobs(a: &mut App) {
    let until = Instant::now() + Duration::from_secs(10);
    while a.split_job.is_some() || a.split_preview.is_some() {
        assert!(Instant::now() < until, "Split did not complete");
        a.split_take_written();
        a.take_split_preview();
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Review of phase O, 12: Split them over two files writes two runs and opens only the first
/// run's note, not one tab per file.
#[test]
fn split_them_over_two_files_opens_one_tab() {
    let (mut a, dir) = open("task-split-tabs", TaskKind::Split, Vec::new());
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let nara = trip(&dir, "nara.md", "Nara");
    a.task_add_paths(vec![kyoto, nara]);
    with_group(&mut a, "Trips");
    // A pristine untitled tab gives its place to the first file opened, so the files in tabs
    // are counted.
    let files = |a: &App| a.docs.tabs.iter().filter(|d| d.path.is_some()).count();
    let tabs = files(&a);
    a.split_background_in_test = true;
    a.task_run();
    assert!(a.split_preview.is_some());
    finish_split_jobs(&mut a);
    assert!(a.plan.is_some(), "kyoto.md's plan");
    a.plan_write();
    assert!(a.split_job.is_some());
    finish_split_jobs(&mut a);
    assert_eq!(files(&a), tabs + 1, "the first run's note opens");
    assert!(a.plan.is_some(), "nara.md's plan");
    a.plan_write();
    assert!(a.split_job.is_some());
    finish_split_jobs(&mut a);
    assert_eq!(files(&a), tabs + 1, "the second run opens no tab");
    assert!(a.task.as_ref().unwrap().files.iter().all(|f| f.done));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C1, 6: the window keeps the size it is drawn at, so what is placed from it
/// after a resize (the group menu, the Add menu) is placed in the window as it is now.
#[test]
fn the_window_keeps_the_size_it_is_drawn_at() {
    let (mut a, dir) = open("task-resized", TaskKind::File, Vec::new());
    a.size = (900, 640);
    a.compose();
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.win, a.logical());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C1, nit: a file another task of the same window has done (Rewrite them,
/// say) does not stop the first run of Split them from opening its note.
#[test]
fn split_after_another_task_in_the_window_still_opens_its_note() {
    let (mut a, dir) = open("task-split-after", TaskKind::Split, Vec::new());
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let done = trip(&dir, "done.md", "Done");
    a.task_add_paths(vec![kyoto, done]);
    with_group(&mut a, "Trips");
    if let Some(s) = a.task.as_mut() {
        s.files[1].done = true;
    }
    let tabs = a.docs.tabs.len();
    a.task_run();
    assert!(a.plan.is_some(), "kyoto.md's plan");
    a.plan_write();
    assert_eq!(
        a.docs.tabs.len(),
        tabs + 1,
        "the first split run's note opens"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C1, 3: a copy never goes into the library folder itself (A7), where the
/// reader would take it for a library file: a group whose folder is the library's is refused,
/// and nothing is copied.
#[test]
fn file_them_never_copies_into_the_library_folder_itself() {
    let (mut a, dir) = open("task-copy-a7", TaskKind::File, Vec::new());
    let desk = dir.join("desk");
    std::fs::create_dir_all(&desk).expect("desk");
    let from = desk.join("notes.md");
    std::fs::write(&from, "# Notes\n").expect("notes");
    a.task_add_paths(vec![from]);
    with_group(&mut a, "Here");
    let library = dir.join("library");
    if let Some(g) = a.task.as_mut().and_then(|s| s.groups.last_mut()) {
        g.home = library.clone();
    }
    a.task_run();
    a.task_file_write();
    assert_eq!(said(&a), crate::commands::strings::LIBRARY_HOME_IS_LIBRARY);
    assert!(!library.join("notes.md").exists(), "nothing is copied");
    assert!(a.task.is_some(), "the window stays");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C1, nit: a file whose very bytes the group's folder holds already, and the
/// library lists, is not listed a second time.
#[test]
fn a_copy_the_library_lists_already_is_not_listed_twice() {
    let (mut a, dir) = open("task-copy-twice", TaskKind::File, Vec::new());
    let md = trip_with_picture(&dir);
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the first run is in");
    let group = dir.join("library").join("Trips.md");
    let once = std::fs::read_to_string(&group).expect("the group file");
    a.task_open(TaskKind::File, vec![md]);
    assert!(
        matches!(a.task.as_ref().map(|s| &s.dest), Some(DestChoice::Group(_))),
        "the one group is chosen"
    );
    a.task_run();
    a.task_file_write();
    assert_eq!(
        std::fs::read_to_string(&group).expect("the group file"),
        once
    );
    assert!(said(&a).contains("lists every one"), "{}", said(&a));
    let _ = std::fs::remove_dir_all(&dir);
}

/// File them on "Move them in" (phase C2): a file filed with its picture goes in as File them's
/// copy does, and then the original and the picture are in the Recycle Bin; "AI runs…" puts them
/// back where they were and takes the copies away.
#[test]
fn move_them_in_moves_the_files_and_undo_puts_them_back() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    let picture = dir.join("desk").join("img").join("beach.png");
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the move is in: {}", said(&a));
    assert!(!md.exists() && !picture.exists(), "moved: {}", said(&a));
    assert!(
        said(&a).contains("1 moved in with 1 picture"),
        "{}",
        said(&a)
    );
    let library = dir.join("library");
    let copy = library.join("Trips").join("trip.md");
    assert_eq!(
        std::fs::read_to_string(&copy).expect("the copy"),
        "# Trip\n\n![Beach](img/beach.png)\n"
    );
    let (list, _) = runs::list_all(&library);
    assert_eq!(list.len(), 1, "one record");
    a.run_undo_for_test(list[0].path.clone());
    assert_eq!(
        std::fs::read_to_string(&md).expect("put back"),
        "# Trip\n\n![Beach](img/beach.png)\n"
    );
    assert_eq!(std::fs::read(&picture).expect("put back"), b"\x89PNG beach");
    assert!(!copy.exists(), "the copy goes once its original is back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C2, 3: a file a tab holds with changes not saved is copied in, not moved:
/// it stays under its tab with its picture, and the message says why.
#[test]
fn a_file_open_with_changes_not_saved_is_copied_not_moved() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-unsaved", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    let picture = dir.join("desk").join("img").join("beach.png");
    let i = open_now(&mut a, &md);
    a.docs.activate(i);
    a.docs.edit(crate::docs::EditOp::Insert("x"), None);
    assert!(a.docs.tabs[i].modified());
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(md.exists() && picture.exists(), "{}", said(&a));
    assert!(
        said(&a).contains(mdedit_core::moves::copy_in::UNSAVED),
        "{}",
        said(&a)
    );
    assert!(dir.join("library").join("Trips").join("trip.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C2, 2: a move whose record would be too large to read back moves nothing:
/// the files are copied in, the copies' record is written, and the message says why.
#[test]
fn a_move_too_large_for_its_record_is_a_copy() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-full", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    let library = dir.join("library");
    let note = library.join("Refs").join("ref.md");
    std::fs::create_dir_all(note.parent().expect("folder")).expect("refs");
    let big = format!(
        "# Ref

[Trip](../../desk/trip.md)

{}",
        "\"
"
        .repeat(1_200_000)
    );
    std::fs::write(&note, &big).expect("note");
    std::fs::write(
        library.join("refs.md"),
        format!(
            "# Refs

{}
",
            mdshared_app::library::link_line("Ref", Path::new("Refs/ref.md"))
        ),
    )
    .expect("refs");
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(md.exists(), "{}", said(&a));
    assert_eq!(std::fs::read_to_string(&note).expect("note"), big);
    assert!(
        said(&a).contains(mdedit_core::moves::copy_in::RECORD_FULL),
        "{}",
        said(&a)
    );
    let (list, _) = runs::list_all(&library);
    assert_eq!(list.len(), 1, "the copies' record");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C2, nit: a tab on a library note the move rewrote is read again at
/// once.
#[test]
fn a_tab_on_a_note_the_move_rewrote_is_read_again() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-tab", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    let library = dir.join("library");
    let note = library.join("Refs").join("ref.md");
    std::fs::create_dir_all(note.parent().expect("folder")).expect("refs");
    std::fs::write(
        &note,
        "# Ref

[Trip](../../desk/trip.md)
",
    )
    .expect("note");
    std::fs::write(
        library.join("refs.md"),
        format!(
            "# Refs

{}
",
            mdshared_app::library::link_line("Ref", Path::new("Refs/ref.md"))
        ),
    )
    .expect("refs");
    let i = open_now(&mut a, &note);
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(!md.exists(), "{}", said(&a));
    let on_disk = std::fs::read_to_string(&note).expect("note");
    assert!(on_disk.contains("../Trips/trip.md"), "{on_disk}");
    let i = a
        .docs
        .tabs
        .iter()
        .position(|d| d.path.as_deref() == Some(note.as_path()))
        .unwrap_or(i);
    // Its tab is read again now, not at the next look at the disk.
    assert!(a.docs.tabs[i].is_loading(), "the tab reloads");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's review of C2, 3: undo of a move does not write a library note a tab holds with
/// changes not saved, and keeps the copy it leads to.
#[test]
fn undo_of_a_move_leaves_a_note_open_with_changes_not_saved() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-undo-unsaved", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    let library = dir.join("library");
    let note = library.join("Refs").join("ref.md");
    std::fs::create_dir_all(note.parent().expect("folder")).expect("refs");
    std::fs::write(
        &note,
        "# Ref

[Trip](../../desk/trip.md)
",
    )
    .expect("note");
    std::fs::write(
        library.join("refs.md"),
        format!(
            "# Refs

{}
",
            mdshared_app::library::link_line("Ref", Path::new("Refs/ref.md"))
        ),
    )
    .expect("refs");
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(!md.exists(), "{}", said(&a));
    let relinked = std::fs::read_to_string(&note).expect("note");
    let i = open_now(&mut a, &note);
    a.docs.activate(i);
    a.docs.edit(crate::docs::EditOp::Insert("x"), None);
    let (list, _) = runs::list_all(&library);
    a.run_undo_for_test(list[0].path.clone());
    assert!(md.exists(), "the original is back");
    assert_eq!(std::fs::read_to_string(&note).expect("note"), relinked);
    assert!(
        library.join("Trips").join("trip.md").exists(),
        "the copy stays"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// On "Move them in" a row says its file is moved in, and the footer warns that files outside
/// the library that link to them are not looked for.
#[test]
fn a_row_says_its_file_is_moved_in() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-note", TaskKind::File, Vec::new());
    let outside = pasta(&dir);
    a.task_add_paths(vec![outside]);
    a.task_act(Hit::FilesGo(FilesGo::Move));
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.copy_note(0), Some("moved in"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's second review of C1, nit: a second Split them in the same window opens its first
/// note too; only the later files of one run open none.
#[test]
fn a_second_split_in_the_same_window_opens_its_note() {
    let (mut a, dir) = open("task-split-twice", TaskKind::Split, Vec::new());
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let nara = trip(&dir, "nara.md", "Nara");
    a.task_add_paths(vec![kyoto, nara]);
    with_group(&mut a, "Trips");
    a.task_run();
    a.plan_write();
    assert!(a.plan.is_some(), "nara.md's plan");
    a.plan_write();
    let tabs = a.docs.tabs.len();
    let window = a.task_parked.take().or_else(|| a.task.take());
    assert!(
        window.as_ref().is_some_and(|w| w.split_opened),
        "the first run opened its note"
    );
    a.task = window;
    let osaka = trip(&dir, "osaka.md", "Osaka");
    a.task_add_paths(vec![osaka]);
    a.task_run();
    assert!(a.plan.is_some(), "osaka.md's plan");
    a.plan_write();
    assert_eq!(a.docs.tabs.len(), tabs + 1, "the second run's note opens");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Fable's re-review of C2: a move of a file the library already lists with these very bytes,
/// beside a new one, leaves the listed one's original where it is, moves the other, and undo of
/// the run puts the other back.
#[test]
fn a_move_beside_a_file_listed_already_can_be_undone() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("task-move-listed", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
    let md = trip_with_picture(&dir);
    a.task_add_paths(vec![md.clone()]);
    with_group(&mut a, "Trips");
    a.task_run();
    a.task_file_write();
    assert!(a.task.is_none(), "the copy is in: {}", said(&a));
    let other = dir.join("desk").join("other.md");
    std::fs::write(&other, "# Other\n").expect("other");
    a.task_open(TaskKind::File, vec![md.clone(), other.clone()]);
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    a.task_file_write();
    assert!(md.exists(), "listed already, left: {}", said(&a));
    assert!(!other.exists(), "moved: {}", said(&a));
    let library = dir.join("library");
    let (list, _) = runs::list_all(&library);
    let moved = list
        .iter()
        .find(|r| runs::load(&r.path, &library).is_some_and(|x| !x.removed.is_empty()))
        .expect("the move's record");
    a.run_undo_for_test(moved.path.clone());
    assert!(other.exists(), "put back: {}", said(&a));
    assert!(md.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the hand-driven run of 2026-11-25 ---------------------------------------------------------

/// The centre of what the window last drew for `hit`.
fn centre_of(a: &App, hit: Hit) -> Option<(f32, f32)> {
    a.task.as_ref().and_then(|s| {
        s.hits
            .iter()
            .find(|(h, _)| *h == hit)
            .map(|(_, r)| (r.x + r.w / 2.0, r.y + r.h / 2.0))
    })
}

/// Finding 1: "Open AI settings" from the window put Settings under it, and the window took the
/// clicks. Settings is in front: the window takes no pointer while it is open, and comes back
/// when it closes with the connection read again.
#[test]
fn settings_opened_from_the_window_is_in_front_and_the_window_comes_back() {
    let (mut a, dir) = open("task-settings-front", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.compose();
    let (x, y) = centre_of(&a, Hit::Cancel).expect("Cancel was drawn");
    a.task_act(Hit::OpenSettings);
    assert!(a.ui.settings.is_some(), "Settings opens");
    assert!(!a.task_is_open(), "the window is not in front of it");
    // Nothing of the window is drawn while Settings is open: the same pixels as Settings with
    // no window at all (review of the task fixes, 2).
    a.compose();
    let with = a.screen.pixels.to_vec();
    let kept = a.task.take();
    a.compose();
    let without = a.screen.pixels.to_vec();
    a.task = kept;
    assert!(
        with == without,
        "the window is not drawn over or under Settings"
    );
    a.pointer_moved(x, y);
    assert_eq!(
        a.task.as_ref().expect("kept").hover,
        None,
        "the pointer over Settings is Settings', not the window's"
    );
    a.docs.prefs.ai_connection = Connection::ClaudeApi;
    a.close_settings();
    assert!(a.task_is_open(), "the window comes back");
    let s = a.task.as_ref().expect("kept");
    assert_eq!(s.files.len(), 1, "as it was");
    assert!(s.ai_on, "with the connection Settings turned on");
}

/// Finding 2: Esc in the new group's box leaves the box (its hint says so), not the window.
#[test]
fn escape_in_the_new_group_box_leaves_the_box() {
    let (mut a, _dir) = open("task-esc-group", TaskKind::File, Vec::new());
    assert_eq!(a.task.as_ref().expect("open").focus, Focus::NewGroup);
    a.task_key(Some(KeyName::Char('R')), Some("R"));
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().expect("the window stays");
    assert_eq!(s.focus, Focus::None);
    assert_eq!(s.new_group.as_ref().map(|f| f.text()), Some("R"), "kept");
}

/// Finding 2: Esc in the instruction leaves it; then a window holding files says once, in the
/// window, what closing drops; any other key takes that back; the next Esc closes.
#[test]
fn escape_leaves_the_instruction_then_says_what_closing_drops() {
    let (mut a, dir) = open("task-esc-setup", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy it");
    a.task_act(Hit::Field);
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().expect("the window stays");
    assert_eq!(s.focus, Focus::None, "the field is left");
    assert_eq!(s.instruction.text(), "Tidy it");
    a.task_key(Some(KeyName::Escape), None);
    let s = a.task.as_ref().expect("the window stays");
    assert_eq!(
        s.notice.as_deref(),
        Some("Esc again closes the window, and the file and the instruction in it go with it.")
    );
    a.task_key(Some(KeyName::Down), None);
    assert!(!a.task.as_ref().expect("open").esc_warned, "taken back");
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task.is_some(), "it says so again first");
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task.is_none(), "and closes");
}

/// Finding 4: Back on a rewrite's review goes back to the window with nothing written and the
/// file still ticked; nothing more is asked until Run.
#[test]
fn back_on_a_rewrite_review_returns_to_the_window_as_it_was() {
    let (mut a, dir) = ai_open("task-review-back", TaskKind::Rewrite, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    let sent = a.task_sent.requests;
    a.ai_review_action(crate::ai::Hit::Back);
    assert!(a.ai.panel.is_none(), "the review goes");
    let s = a.task.as_ref().expect("the window stays");
    assert!(s.files[0].ticked && !s.files[0].done, "the file as it was");
    assert!(s.asking.is_none());
    assert_eq!(a.task_sent.requests, sent, "nothing more is asked");
    assert_eq!(
        std::fs::read_to_string(&text).expect("pasta"),
        "# Pasta\n\nBoil it.\n"
    );
}

/// Finding 4: Cancel on a split's plan goes back to the window with the file still ticked.
#[test]
fn closing_a_split_plan_unwritten_keeps_the_file_ticked() {
    let (mut a, dir) = open("task-split-back", TaskKind::Split, Vec::new());
    let text = dir.join("trip.md");
    std::fs::write(&text, "# Tokyo\n\nintro\n\n## Asakusa\n\nthe river\n").expect("trip");
    a.task_add_paths(vec![text]);
    with_group(&mut a, "Trips");
    a.task_run();
    assert!(a.plan.is_some());
    a.plan_close();
    let s = a.task.as_ref().expect("the window is back");
    assert!(s.files[0].ticked && !s.files[0].done, "as it was");
}

/// Finding 5: Write notes' Files… lists pictures; the other tasks' lists text and code.
#[test]
fn the_files_dialog_of_write_notes_lists_pictures() {
    let (label, list) = crate::platform::task_filter(true);
    assert_eq!(label, "Pictures and text");
    assert!(list.contains(&"png") && list.contains(&"jpg") && list.contains(&"md"));
    let (_, list) = crate::platform::task_filter(false);
    assert!(!list.contains(&"png") && list.contains(&"md"));
}

/// Finding 6: closing the tab "Show what is sent" opened brings the window back; the tab says
/// "would send" before anything was sent.
#[test]
fn closing_the_what_is_sent_tab_brings_the_window_back() {
    let (mut a, dir) = ai_open("task-sent-back", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    let text = a.task_request_text().expect("text");
    assert!(text.starts_with("What the AI task window would send. Nothing has been sent yet."));
    a.task_show_sent();
    assert!(a.task.is_none() && a.task_parked.is_some(), "parked");
    let i = a.docs.active().expect("the tab");
    a.close_tab(i);
    let s = a.task.as_ref().expect("the window is back");
    assert_eq!(s.files.len(), 1);
    assert!(s.sent_tab.is_none());
}

/// Finding 10: "AI task…" opens on the task the window last closed on.
#[test]
fn the_window_opens_again_on_the_last_task() {
    let (mut a, _dir) = open("task-last", TaskKind::File, Vec::new());
    a.task_act(Hit::Kind(TaskKind::Split));
    a.task_close();
    a.command(C::AiTaskFiles);
    assert_eq!(a.task.as_ref().expect("open").task, TaskKind::Split);
}

/// Finding 12: on the plan face a picture File them never sent is under NOT SENT (LEFT OUT with
/// the AI off), not under NOT PLACED, which says the model did not place it.
#[test]
fn what_was_never_sent_is_not_called_not_placed() {
    let (mut a, dir) = open("task-not-sent", TaskKind::File, Vec::new());
    let picture = dir.join("lasagne.jpg");
    std::fs::write(&picture, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture");
    a.task_add_paths(vec![pasta(&dir), picture]);
    with_group(&mut a, "Recipes");
    a.task_run();
    let s = a.task.as_ref().expect("open");
    assert!(s.planned);
    let rows = crate::task_ui::rows(s);
    assert!(rows.contains(&crate::task_ui::ListRow::NotSent));
    assert!(!rows.contains(&crate::task_ui::ListRow::Unplaced));
}

/// Finding 8: "Add N to the library" with no group is off, with the reason.
#[test]
fn add_to_the_library_with_no_group_is_off_with_the_reason() {
    let (mut a, dir) = open("task-no-group-off", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_run();
    let s = a.task.as_mut().expect("open");
    assert!(s.planned);
    s.dest = DestChoice::Decide;
    assert_eq!(
        s.primary_blocked().as_deref(),
        Some(crate::task_ui::CHOOSE_GROUP)
    );
}

/// Review of the task fixes, 1: a review kept from a window since closed has no Back, and Back
/// pressed anyway keeps the review and says why; nothing is thrown away.
#[test]
fn back_on_a_review_whose_window_closed_keeps_the_review() {
    let (mut a, dir) = ai_open("task-back-orphan", TaskKind::Rewrite, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    escape(&mut a);
    assert!(a.ai.kept.is_some(), "the review is kept");
    a.task_close();
    a.command(C::AiShowResult);
    let back = |a: &App| match a.ai.panel.as_ref() {
        Some(Panel::Review(rv)) => rv.file.as_ref().map(|f| f.back),
        _ => None,
    };
    assert_eq!(
        back(&a),
        Some(false),
        "no Back is drawn: no window to go back to"
    );
    a.ai_review_action(crate::ai::Hit::Back);
    assert!(
        matches!(a.ai.panel, Some(Panel::Review(_))),
        "the review stays, its answer with it"
    );
    assert!(said(&a).contains("nothing to go back to"));
    assert_eq!(
        std::fs::read_to_string(&text).expect("pasta"),
        "# Pasta\n\nBoil it.\n"
    );
}

/// Review of the task fixes, 5: Back on a review names the window's button as it reads.
#[test]
fn back_on_a_review_names_the_button_as_it_reads() {
    let (mut a, dir) = ai_open("task-back-label", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    a.ai_review_action(crate::ai::Hit::Back);
    assert_eq!(
        said(&a),
        "pasta.md was not rewritten. \u{201C}Edit 1 file\u{201D} asks for it again; the files \
         rewritten before it stay so."
    );
}

/// Review of the task fixes, 4: what Esc says agrees with what the window holds.
#[test]
fn what_esc_says_agrees_with_what_the_window_holds() {
    let (mut a, dir) = open("task-esc-words", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(
        s.esc_warning(),
        "Esc again closes the window, and the file in it goes with it."
    );
    let two = dir.join("two.md");
    std::fs::write(&two, "# Two\n").expect("two");
    a.task_add_paths(vec![two]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(
        s.esc_warning(),
        "Esc again closes the window, and the 2 files in it go with it."
    );
    let (mut b, _dir) = open("task-esc-words-none", TaskKind::Rewrite, Vec::new());
    let s = b.task.as_mut().expect("open");
    assert_eq!(
        s.esc_warning(),
        "Esc again closes the window, and what is typed in it goes with it."
    );
    s.instruction.set_text("Tidy it");
    assert_eq!(
        s.esc_warning(),
        "Esc again closes the window, and the instruction in it goes with it."
    );
}

/// Review of the task fixes, 7: a rewrite run that ends closes the window, and "AI task…"
/// opens next on Rewrite them as Cancel would have left it.
#[test]
fn a_rewrite_run_that_ends_remembers_its_task() {
    let (mut a, dir) = ai_open("task-last-rewrite", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy it");
    assert_eq!(a.docs.prefs.ai_task, mdedit_core::prefs::AiTask::File);
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    apply_file_review(&mut a);
    assert!(
        a.task.is_none(),
        "the run is over and the window closed: {:?}",
        a.ai.review().and_then(|rv| rv.blocked.as_deref())
    );
    assert_eq!(a.docs.prefs.ai_task, mdedit_core::prefs::AiTask::Rewrite);
}

/// Review of the task fixes, 8: Settings closed over the window reads the saved prompts again,
/// and a file kept without its text for the largest rewrite then is read again.
#[test]
fn settings_closed_over_the_window_reads_the_prompts_and_the_limit_again() {
    let (mut a, dir) = open("task-settings-again", TaskKind::Rewrite, Vec::new());
    a.docs.prefs.ai_rewrite_kb = mdedit_core::prefs::AI_REWRITE_KB_MIN;
    let big = dir.join("big.md");
    std::fs::write(&big, "# Big\n\n".to_string() + &"words ".repeat(3000)).expect("big");
    if let Some(s) = a.task.as_mut() {
        s.limits = crate::task_ui::Limits::of(&a.docs.prefs);
    }
    a.task_add_paths(vec![big]);
    assert!(
        a.task.as_ref().expect("open").files[0].text.is_none(),
        "too long then"
    );
    a.task_act(Hit::OpenSettings);
    a.docs.prefs.ai_rewrite_kb = mdedit_core::prefs::AI_REWRITE_KB_DEFAULT;
    std::fs::write(
        dir.join(mdedit_core::ai::PROMPTS_FILE),
        mdedit_core::ai::append_prompt("", "Tidy", "Tidy it up."),
    )
    .expect("prompts");
    a.close_settings();
    let s = a.task.as_ref().expect("back");
    assert_eq!(s.prompts.len(), 1, "the prompt saved meanwhile is listed");
    assert!(s.files[0].text.is_some(), "the file is read again");
}

/// Review of the task fixes, 9: Close all tabs, which closes "Show what is sent"'s tab too,
/// brings the window back as closing that tab does.
#[test]
fn closing_all_tabs_brings_the_window_back() {
    let (mut a, dir) = ai_open("task-sent-close-all", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_show_sent();
    assert!(a.task.is_none() && a.task_parked.is_some(), "parked");
    a.command(C::CloseAllTabs);
    let s = a.task.as_ref().expect("the window is back");
    assert_eq!(s.files.len(), 1);
}

/// Review of the task fixes, 10: once a request was made, the tab says what is sent for the
/// files ticked now, and how many requests went.
#[test]
fn what_is_sent_after_a_request_says_how_many_went() {
    let (mut a, dir) = ai_open("task-sent-after", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    a.task_sent.requests = 2;
    let text = a.task_request_text().expect("text");
    assert!(text.starts_with(
        "What the AI task window sends for the files ticked now. It has made 2 requests already."
    ));
    a.task_sent.requests = 1;
    let text = a.task_request_text().expect("text");
    assert!(text.contains("It has made 1 request already."));
}

#[test]
fn what_is_sent_with_the_ai_off_uses_the_new_task_names() {
    let (a, _dir) = open("task-sent-off-label", TaskKind::Rewrite, Vec::new());
    assert_eq!(
        a.task_request_text().as_deref(),
        Some(
            "The AI connection is off. Nothing is sent.\n\nFile them and Cut into notes work \
             without a request; Edit each and File its parts need one.\n"
        )
    );
}

/// Review of the task fixes, 10: "Add to the library" with no group is drawn off, and on with
/// one.
#[test]
fn add_to_the_library_is_drawn_off_without_a_group() {
    let (mut a, dir) = open("task-add-drawn-off", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    if let Some(s) = a.task.as_mut() {
        s.dest = DestChoice::Decide;
        s.new_group = None;
        s.focus = Focus::Instruction;
    }
    a.task_run();
    assert!(a.task.as_ref().expect("open").planned);
    let pixel = |a: &mut App| {
        a.compose();
        let (x, y) = centre_of(a, Hit::Primary).expect("the button is drawn");
        let w = a.screen.width as usize;
        let s = a.scale;
        let at = ((y * s) as usize * w + (x * s) as usize) * 4;
        a.screen.pixels[at..at + 4].to_vec()
    };
    let off = pixel(&mut a);
    with_group(&mut a, "Recipes");
    let on = pixel(&mut a);
    assert_ne!(off, on, "off without a group, on with one");
}

/// Review of the task fixes, 14, 17, 18: the words of a file left out, of the header and of
/// an empty Saved prompts.
#[test]
fn the_windows_words_say_what_is_so() {
    let (mut a, _dir) = open("task-words", TaskKind::File, Vec::new());
    let s = a.task.as_mut().expect("open");
    s.ai_on = false;
    assert_eq!(
        s.left_out_note(),
        "unticked",
        "nothing is sent with the AI off"
    );
    s.ai_on = true;
    assert_eq!(s.left_out_note(), "unticked: not sent");
    assert_eq!(
        crate::task_ui::prompts_empty(TaskKind::File),
        "None of this kind yet. Add one in Settings \u{203A} AI \u{203A} Saved prompts \u{203A} \
         Edit, with the line \u{201C}kind: file\u{201D}."
    );
    assert!(!crate::task_ui::HEADER_UNDER.contains("opened"));
}

/// Review of the task fixes, 16: after Esc left the fields a character typed goes into the
/// instruction, and Enter runs nothing: it puts the keyboard back in the instruction.
#[test]
fn after_esc_left_the_fields_typing_goes_to_the_instruction() {
    let (mut a, dir) = open("task-esc-type", TaskKind::Rewrite, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    instruct(&mut a, "Tidy");
    a.task_act(Hit::Field);
    a.task_key(Some(KeyName::End), None);
    a.task_key(Some(KeyName::Escape), None);
    assert_eq!(a.task.as_ref().expect("open").focus, Focus::None);
    a.task_key(Some(KeyName::Char('!')), Some("!"));
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.focus, Focus::Instruction);
    assert_eq!(s.instruction.text(), "Tidy!");
    a.task_key(Some(KeyName::Escape), None);
    a.task_key(Some(KeyName::Enter), None);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.focus, Focus::Instruction, "Enter puts the keyboard back");
    assert!(
        s.asking.is_none() && a.ai.panel.is_none(),
        "and runs nothing"
    );
}

// ---- a folder added: its whole tree, on its own thread (D-247, D-248) -------------------------

/// Runs the window's folder reads to their end and takes each result, as the event loop would.
fn read_folder(a: &mut App) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        while a.task_job.as_ref().is_some_and(|j| j.running()) {
            assert!(std::time::Instant::now() < until, "the folder was not read");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        a.task_add_take();
        if a.task_job.is_none() && a.task_queue.is_empty() {
            return;
        }
        assert!(std::time::Instant::now() < until, "the reads did not end");
    }
}

/// The owner's report of 2026-11-25: a folder added to the window found only the files directly
/// in it. Its whole tree is walked, the folder's own files first, then each subfolder's by name,
/// and every kind of file is kept for `task_probe` to judge.
#[test]
fn a_folder_added_brings_its_whole_tree_its_own_files_first() {
    let (mut a, dir) = open("task-walk-tree", TaskKind::File, Vec::new());
    let folder = dir.join("Dishes");
    std::fs::create_dir_all(folder.join("A/B/C")).expect("folders");
    std::fs::write(folder.join("top.md"), "# Top\n").expect("top");
    std::fs::write(folder.join("A/B/mid.md"), "# Mid\n").expect("mid");
    std::fs::write(folder.join("A/B/C/pic.png"), [0x89, b'P', b'N', b'G']).expect("picture");
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the folder is read on its thread");
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["top.md", "mid.md", "pic.png"], "{names:?}");
    assert_eq!(s.files[0].kind, FileKind::Text);
    assert_eq!(s.files[1].kind, FileKind::Text);
    assert_eq!(s.files[2].kind, FileKind::Picture, "every kind is kept");
    assert!(s.files[2].text.is_none(), "a picture is never read");
    assert_eq!(s.notice, None, "nothing was left out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The import walk's rules: a dot name, the hidden attribute and `target`/`node_modules` folders
/// are left out. A dot file at the top catches the one-level walk, which took it.
#[test]
fn a_folder_added_skips_dot_names_and_the_folders_the_files_pane_leaves_out() {
    let (mut a, dir) = open("task-walk-skips", TaskKind::File, Vec::new());
    let folder = dir.join("Code");
    std::fs::create_dir_all(folder.join(".git")).expect("dot folder");
    std::fs::create_dir_all(folder.join("node_modules")).expect("node_modules");
    std::fs::create_dir_all(folder.join("target")).expect("target");
    std::fs::write(folder.join("real.md"), "# Real\n").expect("real");
    std::fs::write(folder.join(".hidden.md"), "# Hidden\n").expect("hidden file");
    std::fs::write(folder.join(".git/inside.md"), "# Inside\n").expect("inside");
    std::fs::write(folder.join("node_modules/dep.js"), "dep\n").expect("dep");
    std::fs::write(folder.join("target/out.rs"), "out\n").expect("out");
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["real.md"], "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder over the window's cap stops at it and says the rest was left out; the same folder
/// added again adds nothing and says the same, because the rest of it is still left out.
#[test]
fn a_folder_added_over_the_cap_stops_at_it_and_a_second_add_says_the_rest_was_left_out() {
    let (mut a, dir) = open("task-walk-cap", TaskKind::File, Vec::new());
    let folder = dir.join("Many");
    std::fs::create_dir_all(&folder).expect("folders");
    for i in 0..=crate::task_ui::FILES_MAX {
        std::fs::write(folder.join(format!("n{i:05}.md")), "# N\n").expect("a file");
    }
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    // 2,000 files are more than the 200 the question is for (D-249): answer it, and the cap's
    // line is the window's own.
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some(
            format!(
                "Add {} files from Many?",
                mdedit_core::import::group_digits(crate::task_ui::FILES_MAX)
            )
            .as_str()
        )
    );
    answer_question(&mut a);
    read_folder(&mut a);
    let note = format!(
        "Stopped at {} files; the rest of Many was left out.",
        mdedit_core::import::group_digits(crate::task_ui::FILES_MAX)
    );
    {
        let s = a.task.as_ref().expect("the window is open");
        assert_eq!(s.files.len(), crate::task_ui::FILES_MAX);
        assert_eq!(s.notice.as_deref(), Some(note.as_str()));
    }
    // The window has no room left: the same folder adds nothing, and says so, because the files
    // it did not walk are left out all the same (D-250).
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), crate::task_ui::FILES_MAX);
    assert_eq!(s.notice.as_deref(), Some(note.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cap is the room the window has left, and it counts only files it does not hold already:
/// with one of the folder's files in and room for two, the next two come and the fourth is named
/// as left out.
#[test]
fn the_cap_counts_only_the_files_that_are_new() {
    let (a, dir) = open("task-cap-new", TaskKind::File, Vec::new());
    let folder = dir.join("Many");
    std::fs::create_dir_all(&folder).expect("folders");
    for i in 0..4 {
        std::fs::write(folder.join(format!("f{i}.md")), "# F\n").expect("a file");
    }
    let mut known = std::collections::HashSet::new();
    known.insert(super::task::path_key(&folder.join("f0.md")));
    // The walk only, so the test counts the paths it takes before anything is read (D-250).
    let add = super::task::task_read(
        vec![folder.clone()],
        1,
        a.probe(),
        None,
        known,
        2,
        Default::default(),
        false,
        false,
        &|| false,
    );
    let names: Vec<&str> = add
        .walked
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["f1.md", "f2.md"], "{names:?}");
    assert!(!add.notes.is_empty(), "f3.md is there and there is no room");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file added first, then its folder: the file is in once.
#[test]
fn a_file_added_before_its_folder_is_not_added_twice() {
    let (mut a, dir) = open("task-walk-dedup", TaskKind::File, Vec::new());
    let folder = dir.join("Shots");
    std::fs::create_dir_all(&folder).expect("folders");
    let one = folder.join("one.md");
    std::fs::write(&one, "# One\n").expect("one");
    std::fs::write(folder.join("two.md"), "# Two\n").expect("two");
    a.task_add_paths(vec![one]);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 1);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["one.md", "two.md"], "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// While a folder is read the window says so over its list's foot; the line goes when the files
/// are in.
#[test]
fn while_a_folder_is_read_the_window_says_so() {
    let (mut a, dir) = open("task-walk-reading", TaskKind::File, Vec::new());
    let folder = dir.join("Dishes");
    std::fs::create_dir_all(&folder).expect("folders");
    std::fs::write(folder.join("one.md"), "# One\n").expect("one");
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.reading.as_deref(), Some("Dishes"));
    assert_eq!(s.reading_line().as_deref(), Some("Reading Dishes\u{2026}"));
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert!(s.reading_line().is_none(), "the line goes when it is read");
    assert_eq!(s.files.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Esc while a folder is read stops it: nothing of it is added, and the window says so.
#[test]
fn escaping_while_a_folder_is_read_stops_it_and_adds_nothing() {
    let (mut a, dir) = open("task-walk-escape", TaskKind::File, Vec::new());
    let folder = dir.join("Dishes");
    std::fs::create_dir_all(&folder).expect("folders");
    for i in 0..50 {
        std::fs::write(folder.join(format!("f{i}.md")), "# F\n").expect("a file");
    }
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the folder is read on its thread");
    a.task_key(Some(KeyName::Escape), None);
    assert!(a.task_job.is_none(), "the read is stopped");
    {
        let s = a.task.as_ref().expect("the window stays open");
        assert!(s.files.is_empty(), "nothing of it is added");
        assert_eq!(s.notice.as_deref(), Some("Stopped: Dishes was not added."));
        assert!(s.reading.is_none());
    }
    // Its thread ends and hands nothing back.
    std::thread::sleep(std::time::Duration::from_millis(60));
    a.task_add_take();
    let s = a.task.as_ref().expect("the window stays open");
    assert!(s.files.is_empty(), "nothing of it is added");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- a big folder add asks first, before anything is read (D-250) -----------------------------

/// Enter on the question from the instruction field, where the owner would be typing: the field
/// of a new group and the dropdowns have the key first, as they always had (D-250).
fn answer_question(a: &mut App) {
    if let Some(s) = a.task.as_mut() {
        s.focus = Focus::Instruction;
        s.dest_open = false;
        s.add_open = false;
    }
    a.task_key(Some(KeyName::Enter), None);
}

/// A folder of `n` small text files, `prefix` in each name, made under `dir`.
fn many(dir: &Path, name: &str, n: usize) -> PathBuf {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).expect("folders");
    for i in 0..n {
        std::fs::write(folder.join(format!("{i:04}.md")), "# A file\n").expect("a file");
    }
    folder
}

/// 201 new files: the walk counts them and stops there, not one of them read; the window asks,
/// and Enter reads and adds them all, ticked.
#[test]
fn a_folder_add_of_201_files_asks_before_reading_anything() {
    let (mut a, dir) = open("task-ask-201", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    {
        let s = a.task.as_ref().expect("the window is open");
        assert!(s.files.is_empty(), "nothing is in before the answer");
        assert_eq!(s.ask.as_deref(), Some("Add 201 files from Many?"));
        let held = a.task_held.as_ref().expect("the paths are held");
        assert_eq!(held.paths.len(), 201);
    }
    // The job, asked to read a small set, still reads none of these: more than ASK_FILES is
    // walked and counted only (D-250).
    let walked = super::task::task_read(
        vec![folder],
        1,
        a.probe(),
        None,
        Default::default(),
        2_000,
        Default::default(),
        true,
        false,
        &|| false,
    );
    assert_eq!(walked.walked.len(), 201);
    assert_eq!(walked.reads, 0, "not one file was read");
    assert!(walked.files.is_empty());
    answer_question(&mut a);
    assert!(a.task_job.is_some(), "the files are read after the answer");
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), 201);
    assert!(s.files.iter().all(|f| f.ticked), "all of them are ticked");
    assert!(s.ask.is_none(), "the question goes");
    assert!(a.task_held.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Leave them out" adds none of them, and not one of them was read.
#[test]
fn leave_them_out_on_the_question_adds_none() {
    let (mut a, dir) = open("task-ask-leave", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    a.task_act(Hit::AskLeave);
    let s = a.task.as_ref().expect("the window stays open");
    assert!(s.files.is_empty(), "nothing is added");
    assert!(s.ask.is_none(), "the question goes");
    assert!(a.task_held.is_none(), "and nothing is kept");
    assert!(a.task_job.is_none(), "and nothing is read");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Esc on the question leaves them out, and it does not close the window.
#[test]
fn escape_on_the_question_leaves_them_out_and_keeps_the_window() {
    let (mut a, dir) = open("task-ask-esc", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    a.task_key(Some(KeyName::Escape), None);
    let s = a
        .task
        .as_ref()
        .expect("the window stays open on the question");
    assert!(s.files.is_empty(), "nothing is added");
    assert!(s.ask.is_none(), "the question goes");
    assert!(a.task_held.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 200 new files are read and added at once: the question is only for more than 200.
#[test]
fn two_hundred_files_are_added_with_no_question() {
    let (mut a, dir) = open("task-ask-200", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 200);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), 200);
    assert!(s.ask.is_none(), "no question at 200");
    assert!(a.task_held.is_none());
    // At the threshold the same job carries on to the probes, in one read (D-250).
    let read = super::task::task_read(
        vec![folder],
        1,
        a.probe(),
        None,
        Default::default(),
        2_000,
        Default::default(),
        true,
        false,
        &|| false,
    );
    assert!(read.probed);
    assert_eq!(read.reads, 200);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two folders dropped together, as winit sends them (one `DroppedFile` per path), make one read
/// and one question, with the total and the number of folders.
#[test]
fn two_dropped_folders_make_one_question() {
    let (mut a, dir) = open("task-ask-two", TaskKind::File, Vec::new());
    let one = many(&dir, "One", 120);
    let two = many(&dir, "Two", 81);
    a.dropped(one);
    a.dropped(two);
    a.task_flush_drops();
    read_folder(&mut a);
    {
        let s = a.task.as_ref().expect("the window is open");
        assert!(s.files.is_empty(), "nothing is in before the answer");
        assert_eq!(s.ask.as_deref(), Some("Add 201 files from 2 folders?"));
    }
    answer_question(&mut a);
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), 201);
    assert!(s.ask.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder dropped while another is still being read is not lost: it waits for that read, and
/// the question that follows covers both.
#[test]
fn a_drop_during_a_read_is_read_after_it_and_never_lost() {
    let (mut a, dir) = open("task-ask-during", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 300);
    let late = many(&dir, "Late", 50);
    a.dropped(first);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the first folder is read");
    a.dropped(late);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the first read goes on");
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.ask.as_deref(), Some("Add 350 files from 2 folders?"));
    assert!(s.files.is_empty());
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 350);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A drop while the question stands is folded into it, so the question covers the whole set
/// (D-250): the same small add that would go straight in goes into the count instead.
#[test]
fn a_drop_while_the_question_stands_is_folded_into_it() {
    let (mut a, dir) = open("task-ask-fold", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 201 files from First?")
    );
    let extra = many(&dir, "Extra", 5);
    a.dropped(extra);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.ask.as_deref(), Some("Add 206 files from 2 folders?"));
    assert!(s.files.is_empty(), "still nothing is in");
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 206);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bar says both while a read goes on beside the question: the question, then "Reading…".
#[test]
fn the_bar_shows_the_read_beside_the_question() {
    let mut s = crate::task_ui::TaskScreen::new(
        TaskKind::File,
        Vec::new(),
        crate::task_ui::DestChoice::New("Recipes".to_string()),
        Vec::new(),
        "Claude".to_string(),
    );
    s.ask = Some("Add 201 files from Many?".to_string());
    assert_eq!(s.ask_line().as_deref(), Some("Add 201 files from Many?"));
    s.reading = Some("Extra".to_string());
    assert_eq!(
        s.ask_line().as_deref(),
        Some("Add 201 files from Many? Reading Extra\u{2026}")
    );
}

/// A run that ends takes the question and the read with it; the next window starts with nothing
/// of them.
#[test]
fn a_run_that_ends_drops_the_question() {
    let (mut a, dir) = open("task-forget-question", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task_held.is_some());
    a.task_rewrite_finish();
    assert!(a.task.is_none(), "the window ends");
    assert!(a.task_held.is_none() && a.task_job.is_none());
    assert!(a.task_queue.is_empty() && a.task_batch.is_empty());
    a.task_open(TaskKind::File, Vec::new());
    let s = a.task.as_ref().expect("a new window");
    assert!(s.files.is_empty() && s.ask.is_none() && s.reading.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A read started for a window that is gone never reaches the next one: its result is dropped.
#[test]
fn a_new_window_never_takes_an_old_reads_result() {
    let (mut a, dir) = open("task-forget-read", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 2_000);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    let job = a.task_job.take().expect("the read runs");
    a.task_rewrite_finish();
    a.task_open(TaskKind::File, Vec::new());
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while job.running() {
        assert!(std::time::Instant::now() < until, "the read did not end");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.task_job = Some(job);
    a.task_add_take();
    let s = a.task.as_ref().expect("the new window");
    assert!(s.files.is_empty(), "the old read did not reach it");
    assert!(s.ask.is_none() && s.reading.is_none());
    assert!(a.task_held.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A split that parks the window stops its read and its question, so neither hangs on a window
/// that is not in front.
#[test]
fn a_split_that_parks_the_window_stops_its_read() {
    let (mut a, dir) = open("task-split-read", TaskKind::Split, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text]);
    let folder = many(&dir, "Many", 700);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the folder is read");
    a.task_split_start();
    assert!(a.plan_is_open(), "the plan opens");
    assert!(a.task.is_none(), "the window is parked");
    assert!(a.task_job.is_none(), "its read stopped");
    let parked = a.task_parked.as_ref().expect("the window is parked");
    assert!(parked.reading.is_none() && parked.ask.is_none());
    assert!(a.task_held.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the question holds takes its room: a window of 2,000 takes no more, and says so.
#[test]
fn a_full_window_stops_at_its_cap_with_the_note() {
    let (mut a, dir) = open("task-cap-held", TaskKind::File, Vec::new());
    let one = many(&dir, "One", 2_000);
    let two = many(&dir, "Two", 2_000);
    a.task_add_paths(vec![one]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(
        a.task.as_ref().expect("open").ask.is_some(),
        "2,000 is asked about"
    );
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 2_000);
    a.task_add_paths(vec![two]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), crate::task_ui::FILES_MAX);
    assert_eq!(
        s.notice.as_deref(),
        Some("Stopped at 2,000 files; the rest of Two was left out.")
    );
    assert!(s.ask.is_none(), "nothing was held");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the question holds takes the window's room too: 1,500 in and 500 held leave none, so a
/// further folder is left out and named, and the window never passes FILES_MAX (D-250).
#[test]
fn the_question_hands_take_their_room() {
    let (mut a, dir) = open("task-held-room", TaskKind::File, Vec::new());
    let big = many(&dir, "Big", 1_500);
    a.task_add_paths(vec![big]);
    a.task_flush_drops();
    read_folder(&mut a);
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 1_500);
    let held = many(&dir, "Held", 500);
    a.task_add_paths(vec![held]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 500 files from Held?")
    );
    let extra = many(&dir, "Extra", 100);
    a.task_add_paths(vec![extra]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task_held.as_ref().map_or(0, |h| h.paths.len()),
        500,
        "the 100 have no room and are not held"
    );
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 500 files from Held?"),
        "{:?}",
        a.task.as_ref().expect("open").ask
    );
    answer_question(&mut a);
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert_eq!(s.files.len(), crate::task_ui::FILES_MAX);
    assert_eq!(
        s.notice.as_deref(),
        Some("Stopped at 2,000 files; the rest of Extra was left out.")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
/// A dropdown or the new group's field has Enter and Esc first; only with neither does the
/// question take them.
#[test]
fn a_dropdown_takes_enter_and_escape_from_the_question() {
    let (mut a, dir) = open("task-ask-menu", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    if let Some(s) = a.task.as_mut() {
        s.dest_open = true;
        s.dest_hot = Some(0);
    }
    a.task_key(Some(KeyName::Enter), None);
    {
        let s = a.task.as_ref().expect("open");
        assert!(!s.dest_open, "the dropdown took the key");
        assert!(s.ask.is_some(), "the question is still to answer");
        assert!(s.files.is_empty());
    }
    if let Some(s) = a.task.as_mut() {
        s.dest_open = true;
        s.dest_hot = Some(0);
    }
    a.task_key(Some(KeyName::Escape), None);
    {
        let s = a.task.as_ref().expect("open");
        assert!(!s.dest_open);
        assert!(s.ask.is_some(), "Esc closed the dropdown, not the question");
    }
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 201);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The new group's field takes Enter as it always did, with the question standing.
#[test]
fn the_new_groups_field_takes_enter_from_the_question() {
    let (mut a, dir) = open("task-ask-field", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    if let Some(s) = a.task.as_mut() {
        let mut field = mdshared_ui::textfield::TextField::new();
        field.set_text("Recipes");
        s.new_group = Some(field);
        s.focus = Focus::NewGroup;
    }
    a.task_key(Some(KeyName::Enter), None);
    let s = a.task.as_ref().expect("open");
    assert!(s.ask.is_some(), "the field had the key");
    assert!(s.files.is_empty());
    assert!(s.new_group.is_none() || s.focus != Focus::NewGroup);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file added while a folder is read leaves the bar's "Reading…" line alone.
#[test]
fn a_file_added_during_a_read_keeps_the_line() {
    let (mut a, dir) = open("task-ask-file", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 1_000);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    assert!(a.task_job.is_some());
    let late = dir.join("late.md");
    std::fs::write(&late, "# Late\n").expect("late");
    a.task_add_paths(vec![late]);
    {
        let s = a.task.as_ref().expect("open");
        assert!(
            s.files.iter().any(|f| f.name == "late.md"),
            "the file is in"
        );
        assert!(s.reading.is_some(), "the folder's line stays");
    }
    read_folder(&mut a);
    assert_eq!(
        a.task_held.as_ref().map_or(0, |h| h.paths.len()),
        1_000,
        "the folder's 1,000 are held, the file is not counted twice"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The question standing keeps "Make the plan" from running on the window as it is, leaving the
/// held files out silently (D-250).
#[test]
fn the_plan_is_not_made_while_the_question_stands() {
    let (mut a, dir) = open("task-ask-plan", TaskKind::File, Vec::new());
    let text = pasta(&dir);
    a.task_add_paths(vec![text]);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 1);
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    a.task_primary();
    {
        let s = a.task.as_ref().expect("open");
        assert!(!s.planned, "no plan was made");
        assert!(s.asking.is_none(), "and no run started");
        assert!(s.ask.is_some(), "the question is still to answer");
    }
    answer_question(&mut a);
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 202);
    assert!(!s.planned, "the question answered; no plan ran");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder that cannot be read at all adds nothing and says why, in the window (D-250).
#[test]
fn a_folder_that_cannot_be_read_says_so() {
    let (mut a, dir) = open("task-ask-unreadable", TaskKind::File, Vec::new());
    let folder = dir.join("Locked");
    std::fs::create_dir_all(&folder).expect("folders");
    // Queued as a folder and gone before its read: its turn leaves it unreadable.
    a.task_batch.push(folder.clone());
    std::fs::remove_dir_all(&folder).expect("gone");
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    assert!(s.files.is_empty(), "nothing is added");
    assert_eq!(s.notice.as_deref(), Some("Could not read Locked."));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder added to the window leaves the library's own folder out (audit 4, C5; D-250).
#[test]
fn a_folder_added_leaves_the_library_folder_out() {
    let (mut a, dir) = open("task-ask-library", TaskKind::File, Vec::new());
    let library = dir.join("library");
    std::fs::write(dir.join("a.md"), "# A\n").expect("a.md");
    std::fs::write(library.join("note.md"), "# Note\n").expect("note");
    a.task_add_paths(vec![dir.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("the window is open");
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["a.md"], "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Add them" before a fold read ends waits for it: neither the read nor the answer is thrown
/// away (D-251). The late folder then has a question of its own.
#[test]
fn an_answer_while_a_folded_read_runs_is_not_lost() {
    let (mut a, dir) = open("task-answer-wait", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 201 files from First?")
    );
    let late = many(&dir, "Late", 300);
    a.dropped(late);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the late folder is read");
    answer_question(&mut a);
    assert!(
        a.task_answer.is_some(),
        "the answer waits for the read to end"
    );
    assert!(a.task.as_ref().expect("open").ask.is_none());
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 201, "the answer went in");
    assert_eq!(
        s.ask.as_deref(),
        Some("Add 300 files from Late?"),
        "and the read that waited is asked about"
    );
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 501);
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Leave them out" while a folded read runs drops what that read finds, and the window says it
/// is still reading (D-251).
#[test]
fn a_late_question_declined_keeps_its_folded_read_out() {
    let (mut a, dir) = open("task-decline-fold", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 300);
    a.dropped(late);
    a.task_flush_drops();
    a.task_key(Some(KeyName::Escape), None);
    {
        let s = a.task.as_ref().expect("open");
        assert!(s.ask.is_none(), "the question is left out");
        assert!(s.reading.is_some(), "the read keeps its line");
        assert!(a.task_declined, "what that read finds is left out");
    }
    read_folder(&mut a);
    {
        let s = a.task.as_ref().expect("open");
        assert!(s.files.is_empty(), "nothing of either set is in");
        assert!(s.reading.is_none(), "and the line goes");
    }
    // A drop after the decline is a set of its own.
    let after = many(&dir, "After", 5);
    a.task_add_paths(vec![after]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 5);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stop takes the paths waiting on the question as well, and says how many (D-251).
#[test]
fn a_stop_leaves_the_questions_paths_out_too() {
    let (mut a, dir) = open("task-stop-held", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 300);
    a.dropped(late);
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the late folder is read");
    assert!(a.task_add_stop(), "a read was stopped");
    let s = a.task.as_ref().expect("open");
    assert_eq!(
        s.notice.as_deref(),
        Some(
            "Stopped: Late was not added, and the 201 files waiting for the question were left out."
        )
    );
    assert!(s.ask.is_none());
    assert!(a.task_held.is_none() && a.task_answer.is_none());
    assert!(a.task_queue.is_empty());
    // What comes next is a set of its own, not folded into the 201.
    let after = many(&dir, "After", 5);
    a.task_add_paths(vec![after]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    let names: Vec<&str> = s.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A walk keeps both what it could not read and where it stopped (D-251).
#[test]
fn a_walk_keeps_its_unreadable_folder_and_its_stop() {
    let (a, dir) = open("task-notes-both", TaskKind::File, Vec::new());
    let many_here = many(&dir, "Many", 4);
    let gone = dir.join("Gone");
    let add = super::task::task_read(
        vec![gone, many_here],
        1,
        a.probe(),
        None,
        Default::default(),
        2,
        Default::default(),
        false,
        false,
        &|| false,
    );
    let said = add.notes.join(" ");
    assert!(said.contains("Could not read Gone."), "{said}");
    assert!(said.contains("rest of Many was left out"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A window with no room takes no more single files, and says why (D-251).
#[test]
fn a_single_file_beyond_the_windows_room_is_left_out() {
    let (mut a, dir) = open("task-room-single", TaskKind::File, Vec::new());
    let sample = a.task_probe(&pasta(&dir));
    if let Some(s) = a.task.as_mut() {
        for i in 0..crate::task_ui::FILES_MAX {
            let mut f = sample.clone();
            f.path = dir.join(format!("fill-{i}.md"));
            s.files.push(f);
        }
        s.recount_limit();
    }
    let late = dir.join("late.md");
    std::fs::write(&late, "# Late\n").expect("late");
    a.task_add_paths(vec![late]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), crate::task_ui::FILES_MAX);
    assert_eq!(
        s.notice.as_deref(),
        Some("Stopped at 2,000 files; the rest was left out.")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A second "Add them" while one answer waits adds to it through `task_ask_add`: nothing of the
/// earlier folder is lost (D-254). The state is built by hand — a held set, an answer waiting and
/// a read still running — because the window cannot reach it today: the test guards the rule, and
/// does not prove a reachable case.
#[test]
fn a_second_add_them_while_one_answer_waits_merges() {
    let (mut a, dir) = open("task-answer-second-add", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 50);
    a.dropped(late);
    a.task_flush_drops();
    answer_question(&mut a);
    assert!(a.task_answer.is_some(), "First waits for the late read");
    let third = many(&dir, "Third", 60);
    a.dropped(third);
    a.task_flush_drops();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while a.task_job.as_ref().is_some_and(|j| j.running()) {
        assert!(
            std::time::Instant::now() < until,
            "the late folder was not read"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.task_add_take();
    assert!(a.task_job.is_some(), "the third folder is read");
    assert_eq!(a.task_held.as_ref().map_or(0, |h| h.paths.len()), 50);
    // A second "Add them", for the held 50, while First's answer still waits.
    a.task_ask_add();
    assert_eq!(
        a.task_answer.as_ref().map_or(0, |h| h.paths.len()),
        251,
        "First's 201 and Late's 50, not the 50 alone"
    );
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 311, "201 + 50 + 60");
    assert!(s.ask.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Leave them out" drops only its own question and the paths folded into it: an answer already
/// waiting still goes in (D-254). The state is built by hand — a question on screen while an
/// answer waits — because the window cannot reach it today: the test guards the rule, and does
/// not prove a reachable case.
#[test]
fn leave_them_out_keeps_an_answer_already_waiting() {
    let (mut a, dir) = open("task-answer-leave", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 50);
    a.dropped(late);
    a.task_flush_drops();
    answer_question(&mut a);
    let third = many(&dir, "Third", 60);
    a.dropped(third);
    a.task_flush_drops();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while a.task_job.as_ref().is_some_and(|j| j.running()) {
        assert!(
            std::time::Instant::now() < until,
            "the late folder was not read"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.task_add_take();
    assert!(a.task_job.is_some(), "the third folder is read");
    // The question on screen while First's answer waits.
    if let Some(s) = a.task.as_mut() {
        s.ask = Some("Add 50 files from Late?".to_string());
        s.tick += 1;
    }
    a.task_key(Some(KeyName::Escape), None);
    assert!(
        a.task_answer.as_ref().is_some_and(|h| h.paths.len() == 201),
        "the answer already given stays"
    );
    assert!(a.task_held.is_none(), "the question's own paths go");
    assert!(a.task_queue.is_empty());
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 201, "First's files went in");
    assert!(s.ask.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file dropped by name from the folder the question holds is counted once: it goes in, and
/// the count follows while it is still above the threshold (D-251, D-253).
#[test]
fn a_file_from_the_held_folder_is_counted_once() {
    let (mut a, dir) = open("task-held-one", TaskKind::File, Vec::new());
    a.split_background_in_test = true;
    let folder = many(&dir, "Many", 202);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 202 files from Many?")
    );
    a.task_add_paths(vec![folder.join("0001.md")]);
    read_folder(&mut a);
    {
        let s = a.task.as_ref().expect("open");
        assert_eq!(s.files.len(), 1, "the file is in");
        assert_eq!(
            s.ask.as_deref(),
            Some("Add 201 files from Many?"),
            "and the question counts what it still holds"
        );
    }
    assert_eq!(a.task_held.as_ref().map_or(0, |h| h.paths.len()), 201);
    answer_question(&mut a);
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 202, "the folder's 202, each once");
    assert!(s.files.iter().all(|f| f.ticked));
    let _ = std::fs::remove_dir_all(&dir);
}

/// When the question's count falls to the threshold, the rest come in at once and it goes
/// (D-253).
#[test]
fn the_last_two_hundred_of_a_question_come_in_at_once() {
    let (mut a, dir) = open("task-held-threshold", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    a.task_add_paths(vec![folder.join("0001.md")]);
    {
        let s = a.task.as_ref().expect("open");
        assert_eq!(s.files.len(), 1, "the file is in");
        assert!(s.ask.is_none(), "no question for 200");
    }
    assert!(a.task_probing, "the 200 are read at once");
    assert_eq!(a.task_held.as_ref().map_or(0, |h| h.paths.len()), 0);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 201);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An answer already waiting is never replaced: a later answer, or a set that falls to the
/// threshold, adds to it, so no folder is lost silently (D-254).
#[test]
fn an_answer_waiting_is_merged_with_a_later_one_never_replaced() {
    let (mut a, dir) = open("task-answer-merge", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 50);
    a.dropped(late.clone());
    a.task_flush_drops();
    assert!(a.task_job.is_some(), "the late folder is read");
    answer_question(&mut a);
    assert!(a.task_answer.is_some(), "First waits for that read");
    let third = many(&dir, "Third", 60);
    a.dropped(third);
    a.task_flush_drops();
    // The late read ends: its files are held, and the third folder's read starts.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while a.task_job.as_ref().is_some_and(|j| j.running()) {
        assert!(
            std::time::Instant::now() < until,
            "the late folder was not read"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.task_add_take();
    assert!(a.task_job.is_some(), "the third folder is read");
    assert_eq!(a.task_held.as_ref().map_or(0, |h| h.paths.len()), 50);
    // One of the held files by name: 49 left, under the threshold, while that read runs.
    a.task_add_paths(vec![late.join("0001.md")]);
    assert_eq!(
        a.task_answer.as_ref().map_or(0, |h| h.paths.len()),
        250,
        "First's 201 are kept with Late's 49"
    );
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 311, "1 + 201 + 49 + 60");
    assert!(s.ask.is_none());
    assert!(a.task_answer.is_none() && a.task_held.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Esc during the probes of an answered set stops them and gives the button back: the plan can be
/// made on what the window holds (D-253).
#[test]
fn escape_stops_the_probes_and_the_plan_comes_back() {
    let (mut a, dir) = open("task-stop-probes", TaskKind::File, Vec::new());
    let one = pasta(&dir);
    a.task_add_paths(vec![one]);
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    answer_question(&mut a);
    assert!(a.task_probing, "the answer's probes are out");
    a.task_key(Some(KeyName::Escape), None);
    assert!(!a.task_probing, "the stop ends the probes");
    {
        let s = a.task.as_ref().expect("open");
        assert_eq!(s.files.len(), 1, "nothing of them is in");
        assert!(
            s.notice
                .as_deref()
                .is_some_and(|n| n.starts_with("Stopped")),
            "{:?}",
            s.notice
        );
    }
    a.task_primary();
    assert!(
        a.task.as_ref().expect("open").planned,
        "the plan is made on the one file"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder that brings nothing new says so, rather than adding nothing in silence (D-251).
#[test]
fn a_folder_that_brings_nothing_new_says_so() {
    let (mut a, dir) = open("task-nothing-new", TaskKind::File, Vec::new());
    let folder = dir.join("Solo");
    std::fs::create_dir_all(&folder).expect("folder");
    let one = folder.join("one.md");
    std::fs::write(&one, "# One\n").expect("one");
    a.task_add_paths(vec![one]);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 1);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 1, "nothing is added twice");
    assert_eq!(s.notice.as_deref(), Some("Nothing new in Solo."));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file added again is not a file left out: the window takes the "Stopped…" away rather than
/// saying it stopped at the cap (D-252).
#[test]
fn a_file_added_again_is_not_said_to_be_left_out() {
    let (mut a, dir) = open("task-file-again", TaskKind::File, Vec::new());
    let one = pasta(&dir);
    a.task_add_paths(vec![one.clone()]);
    a.task_add_paths(vec![one]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 1, "it is in once");
    assert_eq!(s.notice, None, "and nothing was left out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// "AI task on this file…" for a file the parked window already holds takes nothing away and
/// says nothing about a cap (D-252).
#[test]
fn a_parked_window_takes_its_own_file_again_quietly() {
    let (mut a, dir) = open("task-file-parked", TaskKind::File, Vec::new());
    let one = pasta(&dir);
    a.task_add_paths(vec![one.clone()]);
    a.task_show_sent();
    assert!(a.task.is_none() && a.task_parked.is_some(), "it is parked");
    a.task_open_on_file(one);
    let s = a.task.as_ref().expect("the window is back");
    assert_eq!(s.files.len(), 1, "it is in once");
    assert_eq!(s.notice, None, "and nothing was left out");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An answer's probes start with no folded question behind them, and any later result takes a
/// decline mark away: nothing stale can silence the drop after it (D-252).
#[test]
fn a_probe_job_leaves_no_stale_marks() {
    let (mut a, dir) = open("task-stale-decline", TaskKind::File, Vec::new());
    let first = many(&dir, "First", 201);
    a.task_add_paths(vec![first]);
    a.task_flush_drops();
    read_folder(&mut a);
    let late = many(&dir, "Late", 300);
    a.dropped(late);
    a.task_flush_drops();
    answer_question(&mut a);
    assert!(a.task_answer.is_some(), "the answer waits for the read");
    // The late read's result only: its files join the question, and the answer's probes start.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while a.task_job.as_ref().is_some_and(|j| j.running()) {
        assert!(
            std::time::Instant::now() < until,
            "the late folder was not read"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    a.task_add_take();
    assert!(a.task_probing, "the answer's probes are out");
    assert!(
        !a.task_fold,
        "the probes start with no folded question behind them"
    );
    // A mark left by anything else does not survive the probes' result.
    a.task_declined = true;
    read_folder(&mut a);
    assert!(!a.task_declined, "the probes' result takes it away");
    // And what comes next under a question goes in.
    let big = many(&dir, "Big", 500);
    a.task_add_paths(vec![big]);
    a.task_flush_drops();
    read_folder(&mut a);
    let small = many(&dir, "Small", 5);
    a.dropped(small);
    a.task_flush_drops();
    read_folder(&mut a);
    assert_eq!(
        a.task.as_ref().expect("open").ask.as_deref(),
        Some("Add 805 files from 3 folders?")
    );
    answer_question(&mut a);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 1_006);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The plan waits while answered files wait or are being probed: no run starts with the files the
/// window already holds and these left out (D-252).
#[test]
fn the_plan_waits_for_the_answered_files_to_be_probed() {
    let (mut a, dir) = open("task-plan-wait", TaskKind::File, Vec::new());
    let one = pasta(&dir);
    a.task_add_paths(vec![one]);
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    answer_question(&mut a);
    assert!(a.task_probing, "the answer's probes are out");
    a.task_primary();
    {
        let s = a.task.as_ref().expect("open");
        assert!(!s.planned, "no plan was made on the one file alone");
        assert!(s.asking.is_none(), "and no run started");
    }
    read_folder(&mut a);
    assert!(!a.task_probing);
    assert_eq!(a.task.as_ref().expect("open").files.len(), 202);
    a.task_primary();
    assert!(
        a.task.as_ref().expect("open").planned,
        "with them in, the plan is made"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A held folder dropped again under its own question does not say it brought nothing: the
/// question already accounts for it (D-252).
#[test]
fn a_held_folder_dropped_again_says_nothing() {
    let (mut a, dir) = open("task-held-again", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    a.task_add_paths(vec![folder]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.notice, None, "nothing new is not said under its question");
    assert_eq!(s.ask.as_deref(), Some("Add 201 files from Many?"));
    answer_question(&mut a);
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 201);
    assert_eq!(s.notice, None, "nor after Add them");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two folders dropped together speak for themselves: the one that brought files goes in and the
/// one that brought nothing says so (D-252).
#[test]
fn every_folder_of_a_drop_speaks_for_itself() {
    let (mut a, dir) = open("task-each-folder", TaskKind::File, Vec::new());
    let solo = dir.join("Solo");
    std::fs::create_dir_all(&solo).expect("folder");
    let one = solo.join("one.md");
    std::fs::write(&one, "# One\n").expect("one");
    a.task_add_paths(vec![one]);
    let other = many(&dir, "Other", 3);
    a.task_add_paths(vec![solo, other]);
    a.task_flush_drops();
    read_folder(&mut a);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 4, "the other folder's three came in");
    assert_eq!(s.notice.as_deref(), Some("Nothing new in Solo."));
    let _ = std::fs::remove_dir_all(&dir);
}

/// When every file the question holds is added by name, there is nothing left to ask (D-252).
#[test]
fn a_question_with_nothing_left_behind_goes() {
    let (mut a, dir) = open("task-question-empty", TaskKind::File, Vec::new());
    let folder = many(&dir, "Many", 201);
    a.task_add_paths(vec![folder.clone()]);
    a.task_flush_drops();
    read_folder(&mut a);
    assert!(a.task.as_ref().expect("open").ask.is_some());
    let all: Vec<PathBuf> = (0..201)
        .map(|i| folder.join(format!("{i:04}.md")))
        .collect();
    a.task_add_paths(all);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files.len(), 201, "every one of them came in by name");
    assert_eq!(a.task_held.as_ref().map_or(0, |h| h.paths.len()), 0);
    assert_eq!(s.ask, None, "the question goes with its files");
    let _ = std::fs::remove_dir_all(&dir);
}

/// How far a check may be from its number.
fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-3, "{what}: {got} is not {want}");
}

/// A held track on the files list pages once at the press, again 200 ms later and then every
/// 50 ms, and the release stops it. Time is the `now` the timers are given, as `bars_tests.rs`
/// does.
#[test]
fn the_task_list_track_pages_again_while_held_and_stops_at_release() {
    let dir = scratch("task-page");
    let files: Vec<PathBuf> = (0..60)
        .map(|i| {
            let p = dir.join(format!("note{i}.md"));
            std::fs::write(&p, "# A file\n").expect("a file");
            p
        })
        .collect();
    let (mut a, dir) = open("task-page-list", TaskKind::File, files);
    a.compose();
    let (track, thumb) = a
        .task
        .as_ref()
        .unwrap()
        .list
        .bar()
        .expect("a scrollbar: the list is long");
    let view = f64::from(a.task.as_ref().unwrap().list.view);
    let page = view * 0.9;
    assert!(
        track.bottom() - 4.0 > thumb.bottom() + 20.0,
        "the press is far below the thumb"
    );
    // Press near the bottom of the track, far below the thumb.
    a.ui.mouse = (track.cx(), track.bottom() - 4.0);
    a.task_press();
    let scroll = |a: &App| f64::from(a.task.as_ref().unwrap().list.scroll);
    near(scroll(&a), page, "one page at the press");
    let due = a
        .task
        .as_ref()
        .unwrap()
        .list
        .bar
        .deadline()
        .expect("a repeat is waiting");
    let pressed_at = due - std::time::Duration::from_millis(200);
    a.timers(pressed_at + std::time::Duration::from_millis(199));
    near(scroll(&a), page, "nothing at 199 ms");
    a.timers(due);
    near(scroll(&a), 2.0 * page, "a page at 200 ms");
    assert_eq!(
        a.task.as_ref().unwrap().list.bar.deadline(),
        Some(due + std::time::Duration::from_millis(50))
    );
    a.timers(due + std::time::Duration::from_millis(50));
    near(scroll(&a), 3.0 * page, "then one every 50 ms");
    // Let go: the repeat ends and no wake is asked for.
    a.task_release();
    assert!(
        a.task.as_ref().unwrap().list.bar.deadline().is_none()
            && a.task.as_ref().unwrap().list.bar.held().is_none(),
        "nothing held after the release"
    );
    a.timers(due + std::time::Duration::from_millis(500));
    near(scroll(&a), 3.0 * page, "nothing after the release");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A press on the thumb takes it where it is and the drag follows the pointer; a later release
/// lets it go. The thumb used to take no press at all: its hit won the hit test, so the track
/// branch was never reached.
#[test]
fn a_press_on_the_task_thumb_takes_it_and_the_drag_follows() {
    let dir = scratch("task-thumb");
    let files: Vec<PathBuf> = (0..60)
        .map(|i| {
            let p = dir.join(format!("note{i}.md"));
            std::fs::write(&p, "# A file\n").expect("a file");
            p
        })
        .collect();
    let (mut a, dir) = open("task-thumb-list", TaskKind::File, files);
    a.compose();
    let (track, thumb) = a
        .task
        .as_ref()
        .unwrap()
        .list
        .bar()
        .expect("a scrollbar: the list is long");
    let (x, y) = (thumb.cx(), thumb.cy());
    a.ui.mouse = (x, y);
    a.task_press();
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.list.scroll, 0.0, "the press moves nothing");
    assert!(s.list.bar.held().is_some(), "the thumb is taken");
    // Past the bar's own width and down: the offset still follows the pointer along the bar.
    a.task_pointer(x - 200.0, y + 40.0);
    let moved = a.task.as_ref().unwrap().list.scroll;
    assert!(moved > 0.0, "{moved}");
    a.task_pointer(x, track.bottom() + 500.0);
    let s = a.task.as_ref().unwrap();
    assert!(
        s.list.scroll >= s.list.max_scroll() - 1.0,
        "{} at the end",
        s.list.scroll
    );
    a.task_release();
    let s = a.task.as_ref().unwrap();
    assert!(s.list.bar.held().is_none() && s.list.bar.deadline().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- files of the same bytes (phase 5, item 4; D-332) ------------------------------------

/// A copy of `pasta.md` under another name, so a window can hold two of the same bytes.
fn pasta_twin(dir: &Path) -> PathBuf {
    let p = dir.join("pasta2.md");
    std::fs::write(&p, "# Pasta\n\nBoil it.\n").expect("pasta2");
    p
}

/// The whole pixels of file `i`'s row, as the window last drew them: the mark shows as a
/// different second line, everything else on the row the same.
fn row_pixels(a: &App, i: usize) -> Vec<u8> {
    let (_, r) = a
        .task
        .as_ref()
        .expect("open")
        .hits
        .iter()
        .find(|(h, _)| *h == Hit::File(i))
        .copied()
        .expect("the row was drawn");
    let w = a.screen.width as usize;
    let s = a.scale;
    let y0 = (r.y * s) as usize;
    let y1 = (r.bottom() * s) as usize;
    let x0 = (r.x * s) as usize;
    let x1 = (r.right() * s) as usize;
    let mut out = Vec::new();
    for y in y0..y1 {
        let at = (y * w + x0) * 4;
        out.extend_from_slice(&a.screen.pixels[at..at + (x1 - x0) * 4]);
    }
    out
}

/// Two files of the same bytes: the second's row says "the same as" the first, which says
/// nothing, and their digests are equal.
#[test]
fn two_files_of_the_same_bytes_and_the_second_says_so() {
    let (mut a, dir) = open("task-same-two", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir), pasta_twin(&dir)]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files[0].name, "pasta.md");
    let made = s.files[0].digest.expect("the bytes were read, so hashed");
    assert_eq!(
        s.files[1].digest,
        Some(made),
        "the same bytes, the same digest"
    );
    assert_eq!(s.same_as_of(0), None, "the first of the set says nothing");
    assert_eq!(s.same_as_of(1), Some("pasta.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Three of the same bytes: the later two both name the first of the set.
#[test]
fn three_files_of_the_same_bytes_mark_the_later_two_with_the_first() {
    let (mut a, dir) = open("task-same-three", TaskKind::File, Vec::new());
    let third = dir.join("pasta3.md");
    std::fs::write(&third, "# Pasta\n\nBoil it.\n").expect("pasta3");
    a.task_add_paths(vec![pasta(&dir), pasta_twin(&dir), third]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.same_as_of(0), None);
    assert_eq!(s.same_as_of(1), Some("pasta.md"));
    assert_eq!(s.same_as_of(2), Some("pasta.md"), "both name the first");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files of different bytes say nothing, whatever their names.
#[test]
fn files_of_different_bytes_say_nothing() {
    let (mut a, dir) = open("task-same-different", TaskKind::File, Vec::new());
    let other = dir.join("pasta2.md");
    std::fs::write(&other, "# Soup\n\nWarm it.\n").expect("other");
    a.task_add_paths(vec![pasta(&dir), other]);
    let s = a.task.as_ref().expect("open");
    let first = s.files[0].digest.expect("read, so hashed");
    let second = s.files[1].digest.expect("read, so hashed");
    assert_ne!(first, second, "different bytes, different digests");
    assert_eq!(s.same_as_of(0), None);
    assert_eq!(s.same_as_of(1), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file taken out of the window updates the marks: they are derived from the rows the window
/// holds as they are drawn, not kept from the add. (No way to remove a row from the window
/// exists yet; the test takes it out of the list the rows draw from, as any removal would.)
#[test]
fn removing_a_file_updates_the_marks() {
    let (mut a, dir) = open("task-same-remove", TaskKind::File, Vec::new());
    let third = dir.join("pasta3.md");
    std::fs::write(&third, "# Pasta\n\nBoil it.\n").expect("pasta3");
    a.task_add_paths(vec![pasta(&dir), pasta_twin(&dir), third]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.same_as_of(1), Some("pasta.md"));
    assert_eq!(s.same_as_of(2), Some("pasta.md"));
    // The first of the set gone: the first row says nothing, and the last now names the new
    // first of the set — the marks follow the rows as they stand.
    a.task.as_mut().expect("open").files.remove(0);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.same_as_of(0), None, "pasta2.md is the first now");
    assert_eq!(s.same_as_of(1), Some("pasta2.md"));
    // The last gone too: nothing is marked, one file of its own bytes is left.
    a.task.as_mut().expect("open").files.remove(1);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.same_as_of(0), None);
    // The first added again, now last: it takes the name of whoever stands before it.
    let first = a.task_probe(&dir.join("pasta.md"));
    a.task.as_mut().expect("open").files.push(first);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.same_as_of(1), Some("pasta2.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that cannot be read is never marked, and nothing panics; a twin beside it still is.
#[test]
fn a_file_that_cannot_be_read_is_never_marked() {
    let (mut a, dir) = open("task-same-unreadable", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir), pasta_twin(&dir)]);
    // Gone before its read, as the folder test above does: the probe says why and reads nothing.
    let gone = dir.join("gone.md");
    a.task_add_paths(vec![gone]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files[2].name, "gone.md");
    assert!(
        s.files[2]
            .why
            .as_deref()
            .unwrap_or_default()
            .contains("could not be read"),
        "{:?}",
        s.files[2].why
    );
    assert_eq!(s.files[2].digest, None, "never read, never hashed");
    assert_eq!(s.same_as_of(2), None);
    assert_eq!(
        s.same_as_of(1),
        Some("pasta.md"),
        "the readable twin still is"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two empty files have the same bytes — none of them — and their rows say so; the window reads
/// nothing of an empty file, so its digest is the constant one (D-332).
#[test]
fn two_empty_files_are_marked_the_same() {
    let (mut a, dir) = open("task-same-empty", TaskKind::File, Vec::new());
    let first = dir.join("empty.md");
    std::fs::write(&first, "").expect("empty");
    let second = dir.join("empty2.md");
    std::fs::write(&second, "").expect("empty2");
    a.task_add_paths(vec![first, second]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(
        s.files[0].why.as_deref(),
        Some("empty"),
        "the probe says why"
    );
    let made = s.files[0]
        .digest
        .expect("an empty file is hashed as itself");
    assert_eq!(s.files[1].digest, Some(made));
    assert_eq!(s.same_as_of(0), None, "the first says nothing");
    assert_eq!(s.same_as_of(1), Some("empty.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture's bytes are never read (D-204), so two pictures of the same bytes are never marked;
/// the text files around them still are.
#[test]
fn two_pictures_of_the_same_bytes_are_never_marked() {
    let (mut a, dir) = open("task-same-pictures", TaskKind::File, Vec::new());
    let one = dir.join("lasagne.jpg");
    std::fs::write(&one, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture");
    let two = dir.join("lasagne2.jpg");
    std::fs::write(&two, [0xFF, 0xD8, 0xFF, 0xE0]).expect("picture2");
    a.task_add_paths(vec![one, two, pasta(&dir), pasta_twin(&dir)]);
    let s = a.task.as_ref().expect("open");
    assert_eq!(s.files[0].kind, FileKind::Picture);
    assert_eq!(s.files[1].kind, FileKind::Picture);
    assert_eq!(s.files[0].digest, None, "a picture is never read");
    assert_eq!(s.files[1].digest, None);
    assert_eq!(s.same_as_of(1), None, "nor marked");
    assert_eq!(s.same_as_of(3), Some("pasta.md"), "the text twin still is");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The drawn row: the second of a pair of the same bytes draws a different second line than the
/// same pair of different bytes — the mark — with the name, the tick and the rest the same.
#[test]
fn the_row_of_the_same_bytes_draws_the_same_as_the_earlier_one() {
    let (mut a, dir) = open("task-same-row", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir), pasta_twin(&dir)]);
    a.compose();
    let marked = row_pixels(&a, 1);
    let (mut b, other) = open("task-same-row-plain", TaskKind::File, Vec::new());
    // The same length in bytes as the twin, so the row's size text and everything else on it
    // draws the same and only the mark can make the difference.
    let soup = other.join("pasta2.md");
    std::fs::write(&soup, "# Soups\n\nWarm it.\n").expect("soup");
    b.task_add_paths(vec![pasta(&other), soup]);
    b.compose();
    let plain = row_pixels(&b, 1);
    assert_ne!(marked, plain, "the mark is drawn on the row");
    // The first of the set draws the same as its plain twin: it has no mark.
    let first_marked = row_pixels(&a, 0);
    let first_plain = row_pixels(&b, 0);
    assert_eq!(
        first_marked, first_plain,
        "the first of the set says nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

/// Review of #51, 18: File its parts with only its source in the window still shows the text
/// heading that says every part goes to a new note.
#[test]
fn parts_with_only_the_source_shows_that_every_part_goes_to_a_new_note() {
    let (mut a, dir) = ai_open("parts-source-alone", TaskKind::Parts, Vec::new());
    let source = dir.join("uncategorized.md");
    std::fs::write(&source, "# Unfiled\n\nFirst sauce.\n").unwrap();
    a.task_add_paths(vec![source]);
    choose_parts_source(&mut a);
    let s = a.task.as_ref().unwrap();
    assert_eq!(s.count(), 0);
    let rows = crate::task_ui::rows(s);
    assert!(
        rows.contains(&crate::task_ui::ListRow::Heading(FileKind::Text)),
        "{rows:?}"
    );
}

#[test]
fn gap_empty_rewrite_cleanup_keeps_a_replacement_record() {
    let dir = scratch("gap-empty-record");
    let library = dir.join("library");
    let file = pasta(&dir);
    let (path, record) = runs::start_rewrite(&library, "First", None, &file).unwrap();
    let mut a = app();
    a.session_path = Some(dir.join("settings.ini"));
    a.task_record = Some((path.clone(), record));
    std::fs::write(&path, b"another writer's bytes").unwrap();
    a.task_rewrite_finish();
    assert_eq!(std::fs::read(path).unwrap(), b"another writer's bytes");
}
#[test]
fn gap_restart_finishes_queued_checkpoint() {
    let (mut a, path, library) = queued_final_checkpoint("gap-restart");
    a.activate(crate::ui::Hit::UpdateRestart);
    assert!(a.exit);
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Done
    );
}
#[test]
fn gap_timed_exit_finishes_queued_checkpoint_without_a_session() {
    let (mut a, path, library) = queued_final_checkpoint("gap-timed-exit");
    a.session_path = None;
    a.timed_exit();
    assert!(a.exit);
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Done
    );
}
#[test]
fn release_gate_busy_detached_apply_resumes_from_the_timer_after_settings() {
    busy_detached_apply_from_timer(true);
}

pub(super) fn busy_detached_apply_from_timer(settings: bool) {
    let (mut a, dir) = ai_open("busy-detached-apply", TaskKind::Rewrite, Vec::new());
    let path = pasta(&dir);
    let original = std::fs::read(&path).unwrap();
    a.task_add_paths(vec![path.clone()]);
    instruct(&mut a, "Tidy it");
    a.task_run();
    wait(&mut a, |a| a.ai.panel.is_some());
    a.task = None;
    let file = a.ai.review().unwrap().file.clone().unwrap();
    let library = dir.join("library");
    let (run, record) =
        runs::start_rewrite(&library, &file.instruction, Some(file.sent.clone()), &path).unwrap();
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(
            library
                .join(".run-locks")
                .join(run.file_name().unwrap())
                .with_extension("lock"),
        )
        .unwrap();
    lock.lock().unwrap();
    a.task_detached_record = Some((file, run.clone(), record));
    a.ai_review_action(crate::ai::Hit::Apply);
    assert!(a.task_rewrite_retry.is_some(), "Apply queues a deadline");
    assert_eq!(std::fs::read(&path).unwrap(), original);
    if settings {
        a.open_settings();
        lock.unlock().unwrap();
        a.timers(Instant::now() + Duration::from_millis(200));
        assert!(
            a.task_rewrite_retry.is_some(),
            "Settings holds the approved Apply"
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        a.close_settings();
    } else {
        lock.unlock().unwrap();
    }
    finish_rewrite_retries(&mut a);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "# Done\n");
    let records = runs::list(&library);
    assert_eq!(records.len(), 1, "the retry reused its empty record");
    assert_eq!(records[0].path, run);
    assert_eq!(records[0].record.originals.len(), 1);
}

#[test]
fn release_gate_timed_exit_finishes_even_if_a_checkpoint_is_refused() {
    let (mut a, path, library) = queued_final_checkpoint("timed-exit-checkpoint-refused");
    a.save = true;
    super::task::CHECKPOINT_REFUSAL.set(Some("changed meanwhile"));
    a.timed_exit();
    assert!(a.exit);
    assert!(a.task_rewrite_closes.is_empty());
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Writing
    );
}

#[test]
fn gap_failed_queued_checkpoint_vetoes_close_once() {
    let (mut a, path, library) = queued_final_checkpoint("gap-close-veto");
    super::task::CHECKPOINT_REFUSAL.set(Some("changed meanwhile"));
    a.on_window_event(WindowEvent::CloseRequested);
    assert!(!a.exit);
    assert!(
        a.docs
            .toast_line()
            .unwrap()
            .text
            .contains("changed meanwhile")
    );
    assert_eq!(
        runs::load(&path, &library).unwrap().state,
        runs::State::Writing
    );
    a.on_window_event(WindowEvent::CloseRequested);
    assert!(a.exit);
}

#[test]
fn a_checkpoint_refusal_leaves_the_task_split_selected() {
    let (mut a, dir) = open("task-split-checkpoint-fails", TaskKind::Split, Vec::new());
    let kyoto = trip(&dir, "kyoto.md", "Kyoto");
    let nara = trip(&dir, "nara.md", "Nara");
    a.task_add_paths(vec![kyoto, nara]);
    with_group(&mut a, "Trips");
    a.task_run();
    super::split_write::BEFORE_CHECKPOINT.set(Some(Box::new(|record| {
        std::fs::rename(record, record.with_extension("previous")).unwrap();
        std::fs::write(record, b"not the run record").unwrap();
    })));
    a.plan_write();
    assert!(
        a.plan.is_none(),
        "the next file starts only after a completed run"
    );
    let task = a.task.as_ref().unwrap();
    assert!(task.files.iter().all(|f| !f.done && f.ticked));
    assert!(!task.split_opened);
}

#[test]
fn task_split_drops_ai_if_its_instruction_or_connection_changes_while_loading() {
    for (tag, change_connection) in [
        ("split-instruction-edited", false),
        ("split-connection-edited", true),
    ] {
        let (mut a, dir) = ai_open(tag, TaskKind::Split, Vec::new());
        a.task_add_paths(vec![trip(&dir, "kyoto.md", "Kyoto")]);
        with_group(&mut a, "Trips");
        a.task
            .as_mut()
            .unwrap()
            .instruction
            .set_text("SPLITOK one note");
        a.split_background_in_test = true;
        a.task_run();
        assert!(a.plan.is_none() && a.split_preview.is_some());
        if change_connection {
            a.docs.prefs.ai_connection = Connection::OpenAi;
        } else {
            a.task
                .as_mut()
                .unwrap()
                .instruction
                .set_text("SPLITOK changed while loading");
        }
        finish_split_jobs(&mut a);
        assert!(a.plan.is_some());
        assert!(
            a.ai.split.is_none(),
            "an unsubmitted request went out for {tag}"
        );
    }
}

#[test]
fn file_its_parts_reads_the_request_on_the_worker_before_sending() {
    let (mut a, dir) = ai_open("parts-request-worker", TaskKind::Parts, Vec::new());
    let (source, _) = parts_files(&mut a, &dir);
    choose_parts_source(&mut a);
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    std::fs::write(&source, "# Fresh source\n\nSend this worker snapshot.\n").unwrap();
    a.split_background_in_test = true;
    a.task_run();
    assert!(!a.workflow_reads.is_empty() && a.task.as_ref().unwrap().asking.is_none());
    let apply = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    apply(&mut a);
    let sent = a.task.as_ref().unwrap().asking.as_ref().unwrap();
    assert!(sent.prompt.contains("Send this worker snapshot."));
}

#[test]
fn r11_task_new_group_installs_the_listing_only_after_the_write_worker() {
    let (mut app, dir) = open("task-split-new-group-worker", TaskKind::Split, Vec::new());
    app.split_background_in_test = true;
    let s = app.task.as_mut().unwrap();
    s.new_group = Some(mdshared_ui::textfield::TextField::new());
    s.new_group.as_mut().unwrap().set_text("Worker group");
    app.task_new_group_commit();
    assert!(app.disk_busy() && app.task.as_ref().unwrap().groups.is_empty());
    let work = app.split_job.take().unwrap().wait().unwrap();
    let super::plan_write::SplitWork::ListingEdited(deliver) = work else {
        panic!("group not created")
    };
    deliver(&mut app, true);
    assert_eq!(app.task.as_ref().unwrap().groups[0].name, "Worker group");
    assert!(dir.join("library/Worker group.md").is_file());
}

#[test]
fn r11_task_switch_reads_saved_prompts_in_the_workflow_lane() {
    let (mut app, dir) = open("task-switch-prompt-worker", TaskKind::File, Vec::new());
    std::fs::write(
        dir.join(mdedit_core::ai::PROMPTS_FILE),
        "## Split: New split instruction\n\nWorker prompt.\n",
    )
    .unwrap();
    app.split_background_in_test = true;
    app.task_act(Hit::Kind(TaskKind::Split));
    assert_eq!(app.task.as_ref().unwrap().task, TaskKind::Split);
    assert!(
        app.workflow_reads
            .iter()
            .any(|(lane, _)| *lane == super::disk_scan::ReadLane::TaskPrompts)
    );
}

#[test]
fn r11_settings_return_reads_saved_prompts_in_the_workflow_lane() {
    let (mut app, _) = open("task-settings-prompt-worker", TaskKind::Parts, Vec::new());
    app.split_background_in_test = true;
    app.task_settings_closed();
    assert!(
        app.workflow_reads
            .iter()
            .any(|(lane, _)| *lane == super::disk_scan::ReadLane::TaskPrompts)
    );
}

#[test]
fn r11_parts_preparation_cannot_send_an_old_checkbox_selection() {
    let (mut a, dir) = parts_ready_for_enter("parts-old-selection");
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.split_background_in_test = true;
    a.task_run();
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    a.task.as_mut().unwrap().toggle(1);
    deliver(&mut a);
    assert_eq!(a.task_sent.requests, 0);
    assert!(dir.join("pasta.md").is_file());
}

#[test]
fn r11_parts_preview_cannot_open_for_an_old_option() {
    let (mut a, _) = parts_ready_for_enter("parts-old-preview-option");
    a.split_background_in_test = true;
    a.task_sent_tab();
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    let screen = a.task.as_mut().unwrap();
    screen.parts.take = !screen.parts.take;
    deliver(&mut a);
    assert!(a.task.is_some());
    assert!(a.task_parked.is_none());
}

#[test]
fn r11_parts_malformed_reply_cannot_retry_after_the_provider_changes() {
    let (mut a, _) = parts_ready_for_enter("parts-old-retry-connection");
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.task_run();
    assert_eq!(a.task_sent.requests, 1);
    a.split_background_in_test = true;
    a.task_done("{}");
    let deliver = a.workflow_reads.pop().unwrap().1.wait().unwrap();
    a.docs.prefs.ai_connection = Connection::OpenAi;
    deliver(&mut a);
    assert_eq!(a.task_sent.requests, 1);
    assert!(a.task.as_ref().unwrap().asking.is_none());
}

#[test]
fn r11_parts_stable_snapshot_refuses_replacement_during_the_read() {
    let dir = scratch("parts-source-during-read");
    let path = dir.join("source.md");
    std::fs::write(&path, "# Old\n").unwrap();
    let temp = dir.join("new.md");
    std::fs::write(&temp, "# New\n").unwrap();
    let (mut app, _) = open(
        "parts-stable-read-window",
        TaskKind::Parts,
        vec![path.clone()],
    );
    choose_parts_source(&mut app);
    let submitted =
        crate::task_ui::parts_state::PartsRead::capture(app.task.as_ref().unwrap()).unwrap();
    let replaced = path.clone();
    crate::library_pane::AFTER_STABLE_READ.with(|hook| {
        hook.set(Some(Box::new(move || {
            std::fs::remove_file(&replaced).unwrap();
            std::fs::rename(temp, &replaced).unwrap();
        })))
    });
    assert!(submitted.read().is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "# New\n");
}

#[test]
fn r11_filing_progress_buttons_are_disabled_and_cannot_cancel() {
    let (mut app, _) = open("parts-filing-buttons", TaskKind::Parts, Vec::new());
    app.task.as_mut().unwrap().filing = true;
    app.compose();
    assert!(
        !app.task
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .any(|(hit, _)| matches!(hit, Hit::Cancel | Hit::Primary))
    );
    app.task_act(Hit::Cancel);
    assert!(app.task.is_some());
}

#[test]
fn r12_reply_parsing_survives_showing_the_captured_request() {
    let (mut a, _) = parts_ready_for_enter("parts-show-while-parsing");
    a.task.as_mut().unwrap().instruction.set_text("PARTSSLOW");
    a.task_run();
    assert!(a.task.as_ref().unwrap().asking.is_some());
    a.split_background_in_test = true;
    a.task_done(r#"{"parts":[]}"#);
    a.task_show_sent();
    assert!(a.sent_card_open(), "Show uses the captured request card");
    let (lane, scan) = a.workflow_reads.pop().expect("reply parser");
    assert!(lane == super::disk_scan::ReadLane::PartsReply);
    scan.wait().unwrap()(&mut a);
    assert!(a.task.as_ref().unwrap().parts.ready.is_some());
}

#[test]
fn r12_a_task_cannot_create_a_group_past_the_library_capacity() {
    let (mut a, dir) = open("task-overfull-group", TaskKind::Split, Vec::new());
    let library = dir.join("library");
    for i in 0..mdshared_app::library::MAX_FILES {
        std::fs::write(library.join(format!("Group-{i}.md")), "# Group\n").unwrap();
    }
    let s = a.task.as_mut().unwrap();
    let mut field = mdshared_ui::textfield::TextField::new();
    field.set_text("Too many");
    s.new_group = Some(field);
    a.split_background_in_test = true;
    a.task_new_group_commit();
    let deadline = Instant::now() + Duration::from_secs(8);
    while a.disk_busy() && Instant::now() < deadline {
        a.woken(Wake::SplitWritten);
        std::thread::yield_now();
    }
    assert!(!library.join("Too many.md").exists());
    let notice = a
        .task
        .as_ref()
        .unwrap()
        .notice
        .as_deref()
        .unwrap_or_default();
    assert!(notice.contains("maximum number of groups"), "{notice}");
}

#[test]
fn r12_a_direct_file_add_survives_declining_the_folder_on_the_worker_path() {
    let (mut a, dir) = open("task-explicit-while-asking", TaskKind::File, Vec::new());
    a.split_background_in_test = true;
    let folder = many(&dir, "Many", 202);
    a.task_add_paths(vec![folder.clone()]);
    read_folder(&mut a);
    assert_eq!(a.task_held.as_ref().unwrap().paths.len(), 202);
    let file = folder.join("0001.md");
    a.task_add_paths(vec![file.clone()]);
    // Decline before the worker's explicit result reaches the window.
    a.task_key(Some(KeyName::Escape), None);
    read_folder(&mut a);
    let screen = a.task.as_ref().unwrap();
    assert_eq!(screen.files.len(), 1);
    assert_eq!(screen.files[0].path, file);
    assert!(screen.ask.is_none());
}

#[test]
fn r12_destination_names_are_checked_for_the_approved_plan_on_a_worker() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("copy-names-worker", TaskKind::File, Vec::new());
    with_group(&mut a, "Recipes");
    a.task_add_paths(vec![pasta(&dir)]);
    let screen = a.task.as_mut().unwrap();
    screen.planned = true;
    screen.files_go = FilesGo::Copy;
    screen.files[0].title = Some("Title".into());
    screen.files[0].title_names = true;
    let hit = Hit::FilesGo(FilesGo::Move);
    a.split_background_in_test = true;
    a.task_act(hit);
    let (lane, scan) = a.workflow_reads.pop().expect("name worker");
    assert!(lane == super::disk_scan::ReadLane::CopyNames);
    let apply = scan.wait().unwrap();
    a.task.as_mut().unwrap().dest = DestChoice::Decide;
    apply(&mut a);
    assert!(a.task.as_ref().unwrap().copy_names.is_empty());
}

#[test]
fn r12_ai_menu_and_settings_read_prompts_after_opening() {
    let (mut a, _) = open("cached-ai-menu-settings", TaskKind::Rewrite, Vec::new());
    a.split_background_in_test = true;
    a.open_popup(crate::ui::PopupKind::Ai);
    assert_eq!(a.ui.popup_kind(), Some(crate::ui::PopupKind::Ai));
    assert!(
        a.workflow_reads
            .iter()
            .any(|(lane, _)| *lane == super::disk_scan::ReadLane::AiPrompts)
    );
    a.cancel_workflow_read(super::disk_scan::ReadLane::AiPrompts);
    a.open_settings();
    assert!(a.ui.settings.is_some());
    assert!(
        a.workflow_reads
            .iter()
            .any(|(lane, _)| *lane == super::disk_scan::ReadLane::AiPrompts)
    );
}

#[test]
fn r13_duplicate_explicit_file_leaves_room_for_the_folders_new_file() {
    let (mut a, dir) = open("duplicate-file-does-not-count", TaskKind::File, Vec::new());
    let old = pasta(&dir);
    a.task_add_paths(vec![old.clone()]);
    let files = &mut a.task.as_mut().unwrap().files;
    let first = files[0].clone();
    for i in 1..crate::task_ui::FILES_MAX - 1 {
        let mut row = first.clone();
        row.path = dir.join(format!("already-{i}.md"));
        files.push(row);
    }
    let folder = dir.join("new-folder");
    std::fs::create_dir(&folder).unwrap();
    let fresh = folder.join("fresh.md");
    std::fs::write(&fresh, "# New").unwrap();
    a.split_background_in_test = true;
    a.task_add_paths(vec![old, folder]);
    read_folder(&mut a);
    assert!(
        a.task
            .as_ref()
            .unwrap()
            .files
            .iter()
            .any(|f| f.path == fresh)
    );
}

#[test]
fn r14_file_them_move_follows_a_rewritten_copy_before_stamp_refresh() {
    use mdedit_core::prefs::FilesGo;
    struct Resync(crate::recycle::FolderBin);
    impl crate::recycle::RecycleBin for Resync {
        fn bin_refusal(&self, path: &Path) -> Option<crate::platform::BinRefusal> {
            self.0.bin_refusal(path)
        }
        fn recycle(&mut self, path: &Path) -> Result<(), String> {
            self.0.recycle(path)?;
            if path.extension().is_some_and(|ext| ext == "md") {
                std::fs::write(path, "# A different synced file").map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        fn open(&self) -> bool {
            false
        }
        fn can_open(&self) -> bool {
            false
        }
    }
    let (mut a, dir) = open("file-them-move-follows-tabs", TaskKind::File, Vec::new());
    a.recycle = Box::new(Resync(crate::recycle::FolderBin::new(&dir.join("bin"))));
    let note = trip_with_picture(&dir);
    let old = "# Trip\n\n![Beach](img/beach.png)\nMatch below the picture\n";
    let marker = "Match below the picture";
    std::fs::write(&note, old).unwrap();
    let tab = open_now(&mut a, &note);
    a.ui.find.set_text(marker);
    a.find_in_tabs();
    assert_eq!(
        a.ui.results.target(1).unwrap().2.start,
        old.find(marker).unwrap()
    );
    a.task_add_paths(vec![note.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    let destination = dir.join("library/Trips/trip.md");
    let conflict = destination.parent().unwrap().join("img/beach.png");
    std::fs::create_dir_all(conflict.parent().unwrap()).unwrap();
    std::fs::write(conflict, b"conflicting picture").unwrap();
    a.task_file_write();
    assert_eq!(a.docs.tabs[tab].path.as_ref(), Some(&destination));
    let until = Instant::now() + Duration::from_secs(4);
    while a.docs.tabs[tab].is_loading() && Instant::now() < until {
        a.docs
            .wait_load(Instant::now() + Duration::from_millis(5), None, false);
    }
    let copy = std::fs::read_to_string(destination).unwrap();
    assert!(
        !copy.contains("](img/beach.png)"),
        "the link was rewritten: {copy}"
    );
    assert_eq!(
        a.docs.tabs[tab].ready().unwrap().buffer.rope().to_string(),
        copy
    );
    let now = Instant::now();
    let due = a.results_sync(now).expect("the moved tab was reloaded");
    a.results_sync(due);
    let start = copy.find(marker).unwrap();
    assert_ne!(start, old.find(marker).unwrap());
    while a.ui.results.is_stale(1) {
        assert!(Instant::now() < until);
        a.woken(Wake::Results);
        std::thread::yield_now();
    }
    assert_eq!(
        a.ui.results.target(1).unwrap(),
        (
            a.docs.tabs[tab].path.clone(),
            Some(a.docs.tabs[tab].id),
            start..start + marker.len(),
        )
    );
    a.request(After::CloseTab(a.docs.tabs[tab].id));
    a.results_sync(Instant::now());
    assert!(a.ui.results.is_stale(1));
    while a.ui.results.is_stale(1) {
        assert!(Instant::now() < until);
        a.woken(Wake::Results);
        std::thread::yield_now();
    }
    assert_eq!(
        a.ui.results.hits, 1,
        "the closed tab is read at its moved path"
    );
    assert_eq!(
        a.ui.results.target(1).unwrap().2,
        start..start + marker.len()
    );
    assert_eq!(
        std::fs::read_to_string(note).unwrap(),
        "# A different synced file"
    );
}

#[test]
fn r14_file_them_writes_to_a_hand_written_group_without_home() {
    use mdedit_core::prefs::FilesGo;
    for mode in [FilesGo::Link, FilesGo::Copy] {
        let (mut a, dir) = open("file-them-default-home", TaskKind::File, Vec::new());
        let source = pasta(&dir);
        a.task_close();
        let group = dir.join("library/Recipes.md");
        std::fs::write(&group, "# Recipes\n").unwrap();
        a.task_open(TaskKind::File, vec![source.clone()]);
        a.task_act(Hit::FilesGo(mode));
        a.task_run();
        a.task_file_write();
        assert!(a.task.is_none(), "{}", said(&a));
        assert!(std::fs::read_to_string(group).unwrap().contains("[Pasta]"));
        assert_eq!(
            dir.join("library/Recipes/pasta.md").exists(),
            mode == FilesGo::Copy
        );
    }
}

#[test]
fn r20_f4_follows_a_reopened_tab_through_file_them_move() {
    use crate::commands::CommandId as C;
    use mdedit_core::prefs::FilesGo;

    for rewrite_link in [false, true] {
        let (mut a, dir) = open("reopened-result-move", TaskKind::File, Vec::new());
        a.task_close();
        a.recycle = Box::new(crate::recycle::FolderBin::new(&dir.join("bin")));
        let source = trip_with_picture(&dir);
        let original = "# Trip\n\n![Beach](img/beach.png)\nA unique marker\n";
        let marker = "A unique marker";
        let start = original.find(marker).unwrap();
        std::fs::write(&source, original).unwrap();
        let original_tab = open_now(&mut a, &source);
        let old_id = a.docs.tabs[original_tab].id;
        a.ui.find.set_text(marker);
        a.command(C::FindInTabs);
        a.command(C::CloseResults);
        a.request(After::CloseTab(old_id));
        assert!(!a.ui.results.open && a.docs.tabs.is_empty());

        let load = |a: &mut App, id| {
            let until = Instant::now() + Duration::from_secs(10);
            while a.docs.tabs[a.docs.index_of_id(id).unwrap()].is_loading() {
                assert!(Instant::now() < until, "the note did not load");
                a.docs
                    .wait_load(Instant::now() + Duration::from_millis(5), None, false);
            }
        };
        a.command(C::NextResult);
        let id = a.docs.tabs[a.docs.active().unwrap()].id;
        assert_ne!(id, old_id);
        load(&mut a, id);
        let sel = &a.docs.active_ready().unwrap().view.sel;
        assert_eq!(sel.anchor..sel.caret, start..start + marker.len());

        a.task_open(TaskKind::File, vec![source.clone()]);
        with_group(&mut a, "Trips");
        a.task_act(Hit::FilesGo(FilesGo::Move));
        a.task_run();
        let destination = dir.join("library/Trips/trip.md");
        if rewrite_link {
            let conflict = destination.parent().unwrap().join("img/beach.png");
            std::fs::create_dir_all(conflict.parent().unwrap()).unwrap();
            std::fs::write(conflict, b"conflicting picture").unwrap();
        }
        a.task_file_write();
        assert!(!source.exists());
        let tab = a.docs.index_of_id(id).unwrap();
        assert_eq!(a.docs.tabs[tab].path.as_ref(), Some(&destination));
        load(&mut a, id);
        let copy = std::fs::read_to_string(&destination).unwrap();
        let moved_start = copy.find(marker).unwrap();
        let moved_range = moved_start..moved_start + marker.len();
        assert_eq!(start != moved_start, rewrite_link);

        a.docs.select_in(tab, 0..0, None);
        a.command(C::NextResult);
        assert_eq!(
            a.ui.results.target(1).unwrap().0.as_ref(),
            Some(&destination)
        );
        if rewrite_link {
            assert_eq!(a.docs.tabs[tab].ready().unwrap().view.sel.caret, 0);
            let until = Instant::now() + Duration::from_secs(10);
            while a.ui.results.is_stale(1) {
                assert!(Instant::now() < until, "the moved result did not refresh");
                a.woken(Wake::Results);
                std::thread::sleep(Duration::from_millis(5));
            }
            a.command(C::NextResult);
        }
        assert_eq!(a.docs.active(), Some(tab));
        let sel = &a.docs.active_ready().unwrap().view.sel;
        assert_eq!(sel.anchor..sel.caret, moved_range);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn r15_find_in_files_researches_a_moved_note_after_its_link_was_rewritten() {
    use mdedit_core::prefs::FilesGo;
    let (mut a, dir) = open("file-them-results", TaskKind::File, Vec::new());
    a.recycle = Box::new(crate::recycle::FolderBin::new(&scratch(
        "file-them-results-bin",
    )));
    let source = trip_with_picture(&dir);
    let body = "# Trip\n\n![Beach](img/beach.png)\nA unique marker\n";
    std::fs::write(&source, body).unwrap();
    a.set_folder(dir.clone());
    a.ui.results.kinds.set_text("*.md");
    a.ui.find.set_text("unique marker");
    a.find_in_files();
    let wait = |a: &mut App| {
        let end = Instant::now() + Duration::from_secs(10);
        while matches!(a.ui.results.state, crate::results::State::Running { .. }) {
            assert!(Instant::now() < end);
            a.woken(Wake::Results);
            std::thread::yield_now();
        }
    };
    wait(&mut a);
    let original_range = body.find("unique marker").unwrap();
    assert_eq!(
        a.ui.results.target(1),
        Some((
            Some(source.clone()),
            None,
            original_range..original_range + 13
        ))
    );

    a.task_add_paths(vec![source.clone()]);
    with_group(&mut a, "Trips");
    a.task_act(Hit::FilesGo(FilesGo::Move));
    a.task_run();
    let destination = dir.join("library/Trips/trip.md");
    let conflict = destination.parent().unwrap().join("img/beach.png");
    std::fs::create_dir_all(conflict.parent().unwrap()).unwrap();
    std::fs::write(conflict, b"conflicting picture").unwrap();
    a.task_file_write();
    assert!(!source.exists());
    wait(&mut a);
    let copy = std::fs::read_to_string(&destination).unwrap();
    let moved_range = copy.find("unique marker").unwrap();
    assert_ne!(moved_range, original_range);
    let targets: Vec<_> = (0..a.ui.results.rows.len())
        .filter_map(|row| a.ui.results.target(row))
        .collect();
    assert_eq!(
        targets,
        [(Some(destination), None, moved_range..moved_range + 13)]
    );
}

#[test]
fn r14_file_them_does_not_recreate_a_renamed_destination() {
    let (mut a, dir) = open("file-them-renamed-group", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    with_group(&mut a, "Recipes");
    a.task_run();
    let group = dir.join("library/Recipes.md");
    let renamed = group.with_file_name("Renamed.md");
    std::fs::rename(&group, &renamed).unwrap();
    a.task_file_write();
    assert!(!group.exists() && renamed.exists());
    assert!(said(&a).contains("group is gone"), "{}", said(&a));
    assert!(!dir.join("library/Recipes/pasta.md").exists());
}

#[test]
fn r14_drop_during_file_them_write_is_refused_visibly() {
    let (mut a, dir) = open("file-them-drop-busy", TaskKind::File, Vec::new());
    let first = pasta(&dir);
    a.task_add_paths(vec![first]);
    with_group(&mut a, "Recipes");
    a.task_run();
    a.split_background_in_test = true;
    a.task_file_write();
    if let Some((_, read)) = a.workflow_reads.pop() {
        read.wait().unwrap()(&mut a);
    }
    assert!(a.disk_busy());
    let late = dir.join("late.md");
    std::fs::write(&late, "# Late").unwrap();
    a.dropped(late);
    assert!(
        a.docs
            .toast(Instant::now())
            .unwrap_or("")
            .contains("dropped while writing")
    );
    assert!(a.task_queue.is_empty() && a.task_batch.is_empty() && a.task_job.is_none());
    a.task_say("Another result arrived.");
    let until = Instant::now() + Duration::from_secs(5);
    while a.disk_busy() && Instant::now() < until {
        a.split_take_written();
        std::thread::yield_now();
    }
    assert!(!a.disk_busy());
    assert!(
        a.docs
            .toast(Instant::now())
            .unwrap_or("")
            .contains("dropped while writing")
    );
}

#[test]
fn r14_refused_file_them_reports_a_copy_kept_by_rollback() {
    let (mut a, dir) = open("file-them-refusal-keeps-copy", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    with_group(&mut a, "Recipes");
    a.task_run();
    let copy = dir.join("library/Recipes/pasta.md");
    let group = dir.join("library/Recipes.md");
    let edited = copy.clone();
    super::library_write::between::set(move || {
        std::fs::write(edited, "# Changed copy").unwrap();
        std::fs::write(group, "# Changed group").unwrap();
    });
    let revision = a.library_read_revision;
    a.task_file_write();
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "# Changed copy");
    assert!(
        said(&a)
            .replace('\\', "/")
            .contains(&copy.display().to_string().replace('\\', "/")),
        "{}",
        said(&a)
    );
    assert_ne!(a.library_read_revision, revision);
}

#[test]
fn r14_explicit_capacity_is_checked_before_probing_and_reported_once() {
    let (mut a, dir) = open("file-them-explicit-capacity", TaskKind::File, Vec::new());
    a.task_add_paths(vec![pasta(&dir)]);
    let files = &mut a.task.as_mut().unwrap().files;
    let first = files[0].clone();
    for i in 1..crate::task_ui::FILES_MAX - 1 {
        let mut row = first.clone();
        row.path = dir.join(format!("already-{i}.md"));
        files.push(row);
    }
    let added = dir.join("fits.md");
    let extra = dir.join("extra.md");
    std::fs::write(&added, "# Fits").unwrap();
    std::fs::write(&extra, "# Extra").unwrap();
    let folder = dir.join("new-folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("inside.md"), "# Inside").unwrap();
    let paths = vec![added.clone(), extra, folder];
    let read = super::task::task_read(
        paths.clone(),
        0,
        a.probe(),
        None,
        Default::default(),
        1,
        Default::default(),
        true,
        false,
        &|| false,
    );
    assert_eq!(read.reads, 1);
    assert_eq!(read.notes.len(), 1);
    a.split_background_in_test = true;
    a.task_add_paths(paths);
    read_folder(&mut a);
    assert_eq!(a.task.as_ref().unwrap().files.last().unwrap().path, added);
    assert_eq!(said(&a).matches("Stopped at").count(), 1);
}

#[test]
fn r14_a_late_task_prompt_read_cannot_replace_newer_settings_prompts() {
    let (mut a, _) = open("prompt-read-sequence", TaskKind::File, Vec::new());
    let path = a.ai_prompts_path().unwrap();
    std::fs::write(&path, "## Earlier\nEarlier instruction\n").unwrap();
    a.split_background_in_test = true;
    a.task_settings_closed();
    use super::disk_scan::ReadLane;
    let take = |app: &mut App, lane| {
        let i = app
            .workflow_reads
            .iter()
            .position(|(kind, _)| *kind == lane)
            .unwrap();
        app.workflow_reads.remove(i).1.wait().unwrap()
    };
    let earlier = take(&mut a, ReadLane::TaskPrompts);
    std::fs::write(&path, "## Later\nLater instruction\n").unwrap();
    a.open_settings();
    let later = take(&mut a, ReadLane::AiPrompts);
    let repaint = a.ui.overlay_tick;
    later(&mut a);
    assert!(a.ui.overlay_tick > repaint);
    earlier(&mut a);
    assert_eq!(a.docs.ai_prompts[0].name, "Later");
}
