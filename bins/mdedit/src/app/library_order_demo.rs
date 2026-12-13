//! `--library-demo` shots of the library's sorts, the ages beside its notes (D-307) and the
//! manual sort's drags. The times a sort goes by are the file system's, so the demonstration
//! writes a small library of its own, in a folder of the temporary folder made for this process,
//! with each note's change time set back by a fixed amount and an `opened.ini` of its own; its
//! notes are made one after another, so "Created" has an order too. Nothing of a library of the
//! owner's is read or written.

use super::*;
use crate::library_pane::read_library;
use crate::ui::{Drag, LibAct, PaneFace};
use mdshared_app::library::order::Sort;
use std::time::{Duration, Instant, SystemTime};

/// The demonstration's notes: their file, how long ago each last changed and, for some, how
/// long ago each was opened. Made in this order, so the last is the newest "Created".
const NOTES: &[(&str, u64, Option<u64>)] = &[
    ("work/meetings.md", 400 * DAY, Some(2 * DAY)),
    ("personal/money/budget.md", 65 * DAY, None),
    ("personal/money/taxes.md", 3 * DAY, Some(HOUR)),
    ("inbox.md", 5 * MIN, None),
    ("japan/tokyo/asakusa.md", 130 * DAY, Some(MIN)),
    ("japan/tokyo/food/sushi.md", 12 * DAY, None),
    ("japan/tokyo/food/ramen.md", DAY, None),
    ("japan-packing.md", 7 * HOUR, Some(5 * DAY)),
    ("personal/reading.md", 9 * DAY, None),
    ("work/plan.md", 2 * HOUR, None),
];

const MIN: u64 = 60;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;

/// The three library files.
const GROUPS: &[(&str, &str)] = &[
    (
        "japan.md",
        "# Japan 2025\n\nhome: japan\n\n- [Packing list](japan-packing.md)\n\n## Tokyo\n\n\
         - [Asakusa and the river](japan/tokyo/asakusa.md)\n\n### Food\n\n\
         - [Ramen](japan/tokyo/food/ramen.md)\n- [Sushi counters](japan/tokyo/food/sushi.md)\n",
    ),
    (
        "personal.md",
        "# Personal\n\nhome: personal\n\n- [Inbox](inbox.md)\n\
         - [Reading list](personal/reading.md)\n\n## Money\n\n\
         - [Taxes](personal/money/taxes.md)\n- [Budget 2026](personal/money/budget.md)\n",
    ),
    (
        "work.md",
        "# Work\n\n- [Plan for Q1](work/plan.md)\n- [Meeting notes](work/meetings.md)\n",
    ),
];

/// The folders this process made for the demonstration, removed by [`remove_made`] when its
/// shot is written. Only this process's own: another shots run beside it keeps its folder.
static MADE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// A folder of the temporary folder that is this run's alone: made, never found, so another run's
/// is never used or emptied, and a name never used before, so no "Created" time of an earlier
/// run comes back with it (Windows gives a name made again within seconds its old one).
fn own_folder(base: &Path) -> std::io::Result<PathBuf> {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut last = None;
    for n in 0..64u32 {
        let dir = base.join(format!(
            "mdedit-library-demo-{}-{stamp}-{n}",
            std::process::id()
        ));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no free folder name")))
}

/// A demonstration could not be made: its shot ends with an error.
pub(super) static DEMO_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Removes the folders the demonstration made in this process (review of #53, F21).
pub(super) fn remove_made() {
    let made = MADE
        .lock()
        .map(|mut m| std::mem::take(&mut *m))
        .unwrap_or_default();
    for dir in made {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            eprintln!(
                "mdedit: the library demonstration's folder {} was not removed: {e}",
                dir.display()
            );
        }
    }
}

/// Writes the demonstration's library in a new folder of its own and gives the folder. The
/// seconds are counted back from `now` with half a minute more, so an age read a moment later is
/// the same. The folder is removed with the shot ([`remove_made`]), written whole or not.
fn write_library(base: &Path, now: SystemTime) -> std::io::Result<PathBuf> {
    let dir = own_folder(base)?;
    if let Ok(mut made) = MADE.lock() {
        made.push(dir.clone());
    }
    fill_library(&dir, now)?;
    Ok(dir)
}

/// The demonstration's group files, notes and log of opens, written in `dir`.
fn fill_library(dir: &Path, now: SystemTime) -> std::io::Result<()> {
    for (file, text) in GROUPS {
        std::fs::write(dir.join(file), text)?;
    }
    for (note, changed, _) in NOTES {
        let path = dir.join(note);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let title = note.rsplit('/').next().unwrap_or(note);
        std::fs::write(&path, format!("# {title}\n"))?;
        let when = now - Duration::from_secs(changed + 30);
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(when)?;
        // Apart enough that the system's clock tells each "Created" from the next.
        std::thread::sleep(Duration::from_millis(20));
    }
    // The opens, oldest first: each goes to the top of the log.
    let mut opened: Vec<_> = NOTES
        .iter()
        .filter_map(|(note, _, opened)| opened.map(|ago| (ago, *note)))
        .collect();
    opened.sort_by_key(|o| std::cmp::Reverse(o.0));
    for (ago, note) in opened {
        let when = now - Duration::from_secs(ago + 30);
        mdshared_app::library::times::record_open(dir, &dir.join(note), when)?;
    }
    Ok(())
}

impl App {
    /// `--library-demo sort-menu|sort-<name, changed, opened, created, manual>|manual-drag|
    /// group-drag|search|head-160`: the notes pane over the demonstration's library, with the
    /// sort menu open, in each sort, with a note or a group held between two rows in the manual
    /// sort, the notes library's list searched, or at the narrowest pane. False for a name it
    /// does not know.
    pub(super) fn library_order_demo(&mut self, name: &str) -> bool {
        self.library_order_demo_in(name, &std::env::temp_dir())
    }

    /// [`App::library_order_demo`] with its folder made in `base`.
    pub(super) fn library_order_demo_in(&mut self, name: &str, base: &Path) -> bool {
        let sort = match name {
            "sort-name" => Sort::Name,
            "sort-changed" => Sort::Changed,
            "sort-opened" => Sort::Opened,
            "sort-created" => Sort::Created,
            "sort-menu"
            | "sort-manual"
            | "manual-drag"
            | "group-drag"
            | "search"
            | "head-160"
            | "group-limit"
            | "delete-replaced"
            | "delete-recovered"
            | "delete-listing-changed"
            | "open-log-refused"
            | "move-target-refused"
            | "delete-scan-refused"
            | "add-group-too-large"
            | "add-link-too-large"
            | "note-group-too-large" => Sort::Manual,
            _ => return false,
        };
        let now = SystemTime::now();
        // A demonstration that could not be made says so, on the error stream and in the
        // shot, rather than show an empty pane as if it were one (review of #53, F21).
        let dir = match write_library(base, now) {
            Ok(dir) => dir,
            Err(e) => {
                eprintln!("mdedit: the library demonstration could not be made: {e}");
                self.docs
                    .fail_toast(&format!("The library demonstration could not be made: {e}"));
                DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                return true;
            }
        };
        if name == "open-log-refused" {
            if std::fs::write(
                dir.join(mdshared_app::library::times::OPENED_FILE),
                "not the library's log\n",
            )
            .is_err()
            {
                DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                return true;
            }
            let settings = self.settings_override.replace(dir.join("settings.ini"));
            let library = std::mem::replace(
                &mut self.docs.prefs.library_dir,
                dir.to_string_lossy().into_owned(),
            );
            self.docs.forget_library();
            let note = if self.picture_open()
                && let Some(path) = self.docs.active_doc().and_then(|d| d.path.clone())
            {
                let link = mdshared_app::library::link_line("Picture", &path);
                if std::fs::write(dir.join("work.md"), format!("# Work\n\n{link}\n")).is_err() {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
                path
            } else {
                let note = dir.join("work/plan.md");
                let tab = self.docs.open(&note);
                self.docs.load_now(tab, None, false);
                note
            };
            self.library_opened(&note);
            self.on_window_event(WindowEvent::CloseRequested);
            self.settings_override = settings;
            self.docs.prefs.library_dir = library;
            if let Some(line) = self.docs.toast_line().filter(|line| {
                line.text
                    .starts_with("The last note opens could not be kept")
            }) {
                // Shots clear ordinary toasts. Pass the actual refusal to the toast renderer.
                self.args.toasts.push(format!("!{}", line.text));
            } else {
                eprintln!("mdedit: the library close shot did not get the expected refusal");
                DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            return true;
        }
        if name == "move-target-refused" {
            let path = mdshared_app::library::link_line("Draft", &dir.join(" draft.md"));
            if std::fs::write(dir.join(" draft.md"), "# Draft\n")
                .and_then(|()| {
                    std::fs::write(dir.join("japan.md"), format!("# Japan 2025\n\n{path}\n"))
                })
                .is_err()
            {
                DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                return true;
            }
        }
        if name == "group-limit" {
            let count = mdshared_app::library::MAX_FILES + 6 - GROUPS.len() - 2;
            for i in 0..count {
                if std::fs::write(dir.join(format!("z-group-{i:04}.md")), "# Archive\n").is_err() {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
            }
        }
        self.docs.hold_library_read(read_library(&dir));
        self.docs.library_order.sort = sort;
        self.docs.rearrange_library();
        self.ui.panes.files = true;
        self.ui.set_pane_face(PaneFace::Notes);
        if name == "head-160" {
            // The narrowest pane: the head's two buttons beside the icon switches (F26).
            self.ui.panes.files_w = crate::ui::PANE_MIN;
        }
        self.ui.library.checked = Some(Instant::now());
        self.library_build();
        self.compose();
        match name {
            "delete-recovered" => {
                if std::fs::remove_file(dir.join("work.md")).is_err() {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
                self.docs.hold_library_read(read_library(&dir));
                self.library_build();
                self.args
                    .toasts
                    .push(super::library_write::deletion_recovery_notice(
                        "Work",
                        Path::new("Library/.mdedit-deleted-6100-0/Work.md"),
                    ));
            }
            "delete-listing-changed" => {
                self.args
                    .toasts
                    .push(format!("!{}", super::library_write::DELETE_LISTING_CHANGED));
            }
            "delete-replaced" => {
                self.docs.prefs.library_dir = dir.to_string_lossy().into_owned();
                self.settings_override = Some(dir.join("settings.ini"));
                if let Some(row) = self.ui.library.rows.iter().position(|r| r.label == "Work") {
                    self.act(Act::Library(LibAct::DeleteFile, row));
                    if std::fs::write(
                        dir.join("work.md"),
                        "# Work archive\n- [Meeting notes](work/meetings.md)\n",
                    )
                    .is_ok()
                    {
                        self.library_delete_answer(0);
                    }
                }
                if !self
                    .ui
                    .dialog
                    .as_ref()
                    .is_some_and(|d| d.subject.contains("The file changed"))
                {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            "delete-scan-refused" => {
                self.docs.prefs.library_dir = dir.to_string_lossy().into_owned();
                if std::fs::write(
                    dir.join("oversize.md"),
                    vec![b'x'; mdshared_app::library::MAX_FILE_BYTES + 1],
                )
                .is_ok()
                    && !self.library_delete_file(&dir.join("work.md"))
                    && let Some(line) = self
                        .docs
                        .toast_line()
                        .filter(|l| l.text.contains("checked in full"))
                {
                    self.args.toasts.push(format!("!{}", line.text));
                } else {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            "sort-menu" => {
                if let Some(r) = self.hit_rect(Hit::LibrarySort) {
                    self.ui.mouse = (r.cx(), r.cy());
                    self.library_sort_menu(r.right(), r.bottom() + 4.0, false);
                }
            }
            "manual-drag" => self.demo_hold_between("Inbox", "Packing list"),
            "group-drag" => self.demo_hold_between("Work", "Japan 2025"),
            "move-target-refused" => {
                self.demo_hold_between("Draft", "Plan for Q1");
                self.left_release();
                if let Some(line) = self
                    .docs
                    .toast_line()
                    .filter(|line| line.text.contains("would not read back"))
                {
                    self.args.toasts.push(format!("!{}", line.text));
                } else {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            "add-group-too-large" | "add-link-too-large" | "note-group-too-large" => {
                let note = dir.join("work/draft.md");
                let group = dir.join("work.md");
                let size = mdshared_app::library::MAX_FILE_BYTES
                    + usize::from(name != "add-link-too-large");
                let text = format!("# Work\n{}\n", " ".repeat(size - "# Work\n\n".len()));
                if std::fs::write(&note, "# Draft\n")
                    .and_then(|()| std::fs::write(&group, text))
                    .is_err()
                {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
                if name == "note-group-too-large" {
                    self.docs.prefs.library_dir = dir.to_string_lossy().into_owned();
                    self.docs.prefs.ai_connection = mdedit_core::ai::Connection::ClaudeApi;
                    self.note_file_picked(group, Some(note));
                    if !self
                        .note
                        .as_ref()
                        .and_then(|card| card.blocked.as_ref())
                        .is_some_and(|why| why.contains("larger than a library file"))
                    {
                        DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    return true;
                }
                let tab = self.docs.open(&note);
                self.docs.load_now(tab, None, false);
                self.library_put(&group, &[]);
                if let Some(line) = self
                    .docs
                    .toast_line()
                    .filter(|line| line.text.starts_with("Could not add the note to work.md"))
                {
                    self.args.toasts.push(format!("!{}", line.text));
                } else {
                    DEMO_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            "search" => {
                self.palette
                    .open_library(&self.docs, &self.ui, &mut self.macros);
                if let Some(open) = self.palette.open.as_mut() {
                    open.palette.set_query("t");
                }
                self.palette
                    .sync(&self.docs, &self.ui, &mut self.macros, false);
            }
            _ => {}
        }
        true
    }

    /// The row labelled `held` pressed and carried, moving, to just above the row labelled
    /// `above` (its top quarter), as a drag in the manual sort leaves it before the release.
    fn demo_hold_between(&mut self, held: &str, above: &str) {
        let at = |label: &str| self.ui.library.rows.iter().position(|r| r.label == label);
        let (Some(from), Some(to)) = (at(held), at(above)) else {
            return;
        };
        let (Some(row), Some(area)) =
            (self.hit_rect(Hit::LibraryRow(to)), self.library_list_area())
        else {
            return;
        };
        self.ui.library.hold(from);
        self.ui.mouse = (row.x + 90.0, row.y + 2.0);
        let (x, y) = self.ui.mouse;
        self.ui.library.aim(x, y, area, true);
        self.ui.drag = Some(Drag::LibraryNote {
            row: from,
            x,
            y: y - 40.0,
            moving: true,
        });
    }
}
