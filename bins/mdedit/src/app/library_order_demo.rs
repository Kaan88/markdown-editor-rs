//! `--library-demo` shots of the library's sorts, the ages beside its notes (D-307) and the
//! manual sort's drags. The times a sort goes by are the file system's, so the demonstration
//! writes a small library of its own, in a folder of the temporary folder made for this process,
//! with each note's change time set back by a fixed amount and an `opened.ini` of its own; its
//! notes are made one after another, so "Created" has an order too. Nothing of a library of the
//! owner's is read or written.

use super::*;
use crate::library_pane::read_library;
use crate::ui::PaneFace;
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

/// Writes the demonstration's library in a new folder and gives the folder. The seconds are
/// counted back from `now` with half a minute more, so an age read a moment later is the same.
fn write_library(now: SystemTime) -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir();
    // A folder of an earlier run is let go of: a name used again within seconds would get its
    // old creation time back on Windows, which "Created" goes by.
    if let Ok(old) = std::fs::read_dir(&base) {
        for entry in old.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("mdedit-library-demo-")
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let dir = base.join(format!("mdedit-library-demo-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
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
        mdshared_app::library::times::record_open(&dir, &dir.join(note), when)?;
    }
    Ok(dir)
}

impl App {
    /// `--library-demo sort-menu|sort-<name, changed, opened, created, manual>|search`: the notes pane over the demonstration's library, with the sort menu
    /// open, in each sort, or the notes library's list searched. False for a name it does not know.
    pub(super) fn library_order_demo(&mut self, name: &str) -> bool {
        let sort = match name {
            "sort-name" => Sort::Name,
            "sort-changed" => Sort::Changed,
            "sort-opened" => Sort::Opened,
            "sort-created" => Sort::Created,
            "sort-menu" | "sort-manual" | "search" => Sort::Manual,
            _ => return false,
        };
        let now = SystemTime::now();
        let Ok(dir) = write_library(now) else {
            return true;
        };
        self.docs.hold_library_read(read_library(&dir));
        self.docs.library_order.sort = sort;
        self.docs.rearrange_library();
        self.ui.panes.files = true;
        self.ui.set_pane_face(PaneFace::Notes);
        self.ui.library.checked = Some(Instant::now());
        self.library_build();
        self.compose();
        match name {
            "sort-menu" => {
                if let Some(r) = self.hit_rect(Hit::LibrarySort) {
                    self.ui.mouse = (r.cx(), r.cy());
                    self.library_sort_menu(r.right(), r.bottom() + 4.0, false);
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
}
