//! The AI task window over files (`docs/ai-library-plan.md` 5.6, phase W): its state, the
//! numbers of its layout and what a file is to a task. `task_draw.rs` draws it and
//! `app/task.rs` is the window's part. Nothing here reads the disk: a file is probed by
//! `App::task_add` and the result is held in a [`FileEntry`].
//!
//! The window takes files, not the open document, and nothing it is given is opened in a tab.
//! Three kinds of file (text, picture, other) are decided when one is added and shown as three
//! groups, each saying what happens to it for the task chosen.

use mdedit_core::ai::PromptKind;
use mdedit_core::moves::copy_in::NameFault;
use mdedit_core::split::answer;
use mdshared_ui::gfx::{Face, Rect};
use mdshared_ui::scroll::{BarPointer, scrollbar};
use mdshared_ui::textfield::{EditLabels, FieldArea, FieldHit, FieldInput, TextField};
use std::path::{Path, PathBuf};

#[path = "task_parts.rs"]
pub(crate) mod parts_state;
use parts_state::PartsState;

#[path = "task_examples.rs"]
pub(crate) mod examples;

// ---- the numbers of the layout ----------------------------------------------------------------------

pub const CARD_W: f32 = 880.0;
pub const CARD_H: f32 = 704.0;
pub const HEADER_H: f32 = 64.0;
pub const TASK_H: f32 = 36.0;
pub const FIELD_H: f32 = 36.0;
pub const PROMPTS_H: f32 = 96.0;
pub const DEST_H: f32 = 40.0;
pub const PROMPT_ROW: f32 = 44.0;
/// A line of the examples shown where the task has no saved prompt: five fit [`PROMPTS_H`].
pub const EXAMPLE_ROW: f32 = 16.0;
pub const GROUP_H: f32 = 26.0;
pub const ROW_H: f32 = 34.0;
/// A picture's row on Write notes: its thumbnail beside the name (pictures plan 5).
pub const PICTURE_ROW_H: f32 = 52.0;
/// The thumbnail's square on that row.
pub const THUMB: f32 = 40.0;

/// The card for a `w` x `h` window.
/// The card for a `w` x `h` window. It grows with a large window, up to [`CARD_W_MAX`] by
/// [`CARD_H_MAX`], keeping 200 px of the window either side and 48 above and below; at the
/// default 1280 x 800 it is 880 x 704 as before (the hand-driven run, finding 11).
pub fn card(w: f32, h: f32) -> Rect {
    let cw = (w - 400.0).clamp(CARD_W, CARD_W_MAX);
    let ch = (h - 96.0).clamp(CARD_H, CARD_H_MAX);
    mdshared_ui::overlay::dialog_card(cw, ch, w, h)
}

pub const CARD_W_MAX: f32 = 1240.0;
pub const CARD_H_MAX: f32 = 1000.0;

/// The height of a line of the Add menu.
pub const ADD_ROW_H: f32 = 30.0;

/// How many lines the Add menu has room for inside the card, under its button, in a window
/// `w` by `h`: at least one, for "Files…". The tabs beyond it are left out of the menu, so
/// "Files…", its last line, can always be clicked.
pub fn add_menu_lines(w: f32, h: f32) -> usize {
    let r = card(w, h);
    // The menu starts 4 px under the button (19 px down the card, 30 px high) and keeps 8 px
    // of the card under it; it has 4 px inside at the top and the bottom.
    let top = r.y + 19.0 + 30.0 + 4.0;
    let room = r.bottom() - 8.0 - top - 8.0;
    ((room / ADD_ROW_H).floor().max(1.0)) as usize
}

/// Where the parts of the card go.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub header: Rect,
    pub task: Rect,
    pub field: Rect,
    pub prompts: Rect,
    pub dest: Rect,
    pub list: Rect,
    pub footer: Rect,
}

pub fn geo(card: Rect) -> Geo {
    geo_with_files_row(card, false)
}

pub fn geo_with_files_row(card: Rect, files_row: bool) -> Geo {
    geo_with_rows(card, files_row, false)
}

pub fn geo_with_rows(card: Rect, files_row: bool, source_rows: bool) -> Geo {
    let pad = mdshared_ui::overlay::DIALOG_PAD;
    let x = card.x + pad;
    let w = card.w - 2.0 * pad;
    let footer = Rect::new(
        card.x,
        card.bottom() - mdshared_ui::overlay::DIALOG_FOOTER,
        card.w,
        mdshared_ui::overlay::DIALOG_FOOTER,
    );
    let header = Rect::new(card.x, card.y, card.w, HEADER_H);
    let task = Rect::new(x, header.bottom() + 8.0, w, TASK_H);
    let field = Rect::new(
        x,
        task.bottom() + 12.0 + if files_row { 44.0 } else { 0.0 },
        w,
        FIELD_H,
    );
    // At narrow widths one saved prompt still fits, with room for TAKE FROM and
    // THE SOURCE on separate rows rather than an unreadably narrow source picker.
    let prompts = Rect::new(
        x,
        field.bottom() + 8.0,
        w,
        if source_rows { 64.0 } else { PROMPTS_H },
    );
    let dest = Rect::new(
        x,
        prompts.bottom() + 8.0,
        w,
        DEST_H + if source_rows { 36.0 } else { 0.0 },
    );
    let list = Rect::new(
        card.x + 1.0,
        dest.bottom() + 8.0,
        card.w - 2.0,
        (footer.y - dest.bottom() - 14.0).max(0.0),
    );
    Geo {
        header,
        task,
        field,
        prompts,
        dest,
        list,
        footer,
    }
}

/// The WHERE IT GOES row of File them and Split them: the group's button, File them's section
/// field, and the room left for the folder the files go to. Each part is cut to the row, so
/// nothing overlaps at any width the window allows (the owner's report, 2026-11-24: the folder
/// was drawn over the section field). `folder` is `None` when less than [`FOLDER_MIN`] is left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DestRow {
    pub button: Rect,
    pub section: Option<Rect>,
    pub folder: Option<Rect>,
}

/// The label's column, left of the button.
pub const DEST_LABEL_W: f32 = 100.0;
/// Below this the folder is left out of the row: the button still names the group.
pub const FOLDER_MIN: f32 = 72.0;

/// The row for a card whose inner part starts at `x` and is `inner` wide, its top at `y`.
pub fn dest_row(x: f32, inner: f32, y: f32, with_section: bool) -> DestRow {
    const GAP: f32 = 12.0;
    let right = x + inner;
    let start = x + DEST_LABEL_W;
    let room = (right - start).max(0.0);
    let (button_w, section_w) = if with_section {
        // Each as wide as it was (240 and 180) while the row has room; narrower in proportion
        // when it does not.
        let both = (room - GAP).max(0.0);
        let scale = (both / 420.0).min(1.0);
        ((240.0 * scale).floor(), (180.0 * scale).floor())
    } else {
        (240.0_f32.min(room), 0.0)
    };
    let button = Rect::new(start, y + 2.0, button_w, 30.0);
    let section = with_section.then(|| Rect::new(button.right() + GAP, y + 2.0, section_w, 30.0));
    let taken = section.map_or(button.right(), |s| s.right());
    let left = taken + GAP;
    let folder = (right - left >= FOLDER_MIN).then(|| Rect::new(left, y, right - left, DEST_H));
    DestRow {
        button,
        section,
        folder,
    }
}

// ---- what a task is, and what a file is -------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskKind {
    /// Write them up (pictures plan): notes from pictures and text files.
    Notes,
    File,
    Split,
    Rewrite,
    Parts,
}

impl TaskKind {
    pub const ALL: [TaskKind; 5] = [
        TaskKind::Notes,
        TaskKind::File,
        TaskKind::Split,
        TaskKind::Rewrite,
        TaskKind::Parts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TaskKind::Notes => "Write them up",
            TaskKind::File => "File them",
            TaskKind::Split => "Cut into notes",
            TaskKind::Rewrite => "Edit each",
            TaskKind::Parts => "File its parts",
        }
    }

    pub fn narrow_label(self) -> &'static str {
        match self {
            TaskKind::Notes => "Write up",
            TaskKind::File => "File",
            TaskKind::Split => "Cut",
            TaskKind::Rewrite => "Edit",
            TaskKind::Parts => "File parts",
        }
    }

    /// As the settings keep it: "AI task…" opens on the task the window last closed on.
    pub fn pref(self) -> mdedit_core::prefs::AiTask {
        use mdedit_core::prefs::AiTask;
        match self {
            TaskKind::Notes => AiTask::Notes,
            TaskKind::File => AiTask::File,
            TaskKind::Split => AiTask::Split,
            TaskKind::Rewrite => AiTask::Rewrite,
            TaskKind::Parts => AiTask::Parts,
        }
    }

    pub fn of_pref(t: mdedit_core::prefs::AiTask) -> TaskKind {
        use mdedit_core::prefs::AiTask;
        match t {
            AiTask::Notes => TaskKind::Notes,
            AiTask::File => TaskKind::File,
            AiTask::Split => TaskKind::Split,
            AiTask::Rewrite => TaskKind::Rewrite,
            AiTask::Parts => TaskKind::Parts,
        }
    }

    /// The saved prompts this task lists.
    pub fn prompt_kind(self) -> PromptKind {
        match self {
            TaskKind::Notes => PromptKind::Notes,
            TaskKind::File => PromptKind::File,
            TaskKind::Split => PromptKind::Split,
            TaskKind::Rewrite => PromptKind::Rewrite,
            TaskKind::Parts => PromptKind::Parts,
        }
    }

    pub fn needs_ai(self) -> bool {
        matches!(self, Self::Rewrite | Self::Parts)
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            TaskKind::Notes => {
                "What should the notes be? For example: one note per room, with what to buy"
            }
            TaskKind::File => "How should they be filed? For example: by dish and by occasion",
            TaskKind::Split => "How should each be cut? For example: one note per chapter",
            TaskKind::Rewrite => "What should change? For example: make the prices a table",
            TaskKind::Parts => "What goes where? Empty files each part by what it is about.",
        }
    }
}

/// What a task does, and what leaves the machine. The off wording never promises a send.
pub fn tip(task: TaskKind, ai_on: bool) -> String {
    let (first, second) = match task {
        TaskKind::Notes => (
            "Writes new notes from the pictures and text you add; your own files stay as they are.",
            "The pictures and the text are sent whole, and nothing is written until you have looked at the plan.",
        ),
        TaskKind::File => (
            "Puts the files in a group of your library, linked, copied or moved as THE FILES says; their text is not changed.",
            "A short digest of each text file is sent, never a picture, and nothing is written before the plan.",
        ),
        TaskKind::Split => (
            "Cuts each file into new notes made of its own lines, after you have seen the plan; the file stays as it is.",
            "Nothing is sent unless you ask the AI on the plan, and then only headings and the start of each paragraph.",
        ),
        TaskKind::Rewrite => (
            "Changes each file where it is, one file at a time.",
            "The file is sent whole, and nothing is written until you have gone through its changes; its original is kept in AI runs.",
        ),
        TaskKind::Parts => (
            "Moves parts of one note into your other notes, under the heading that fits, or into new notes beside it.",
            "That note is sent whole and the others as headings and paragraph starts; with none ticked, every part goes to a new note. Nothing is written until you have ticked the parts.",
        ),
    };
    let second = if ai_on {
        second
    } else if task.needs_ai() {
        "The AI is off, and this needs it: Settings › AI turns it on."
    } else {
        "The AI is off: nothing is sent, and the plan is made here."
    };
    format!("{first} {second}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Text,
    Picture,
    Other,
}

impl FileKind {
    /// What the group heading says of this kind of file for `task`.
    pub fn heading(self, task: TaskKind) -> &'static str {
        match (self, task) {
            (FileKind::Text, TaskKind::Notes) => {
                "TEXT \u{00B7} READ AND SENT WHOLE, WITH WHAT THE PICTURES SHOW"
            }
            (FileKind::Picture, TaskKind::Notes) => crate::notes_task::pictures_heading(true, true),
            (FileKind::Text, TaskKind::File) => "TEXT \u{00B7} READ AND SENT: A DIGEST GOES",
            (FileKind::Text, TaskKind::Parts) => {
                "FILED INTO · THE HEADINGS AND THE START OF EACH PARAGRAPH ARE SENT"
            }
            (FileKind::Text, _) => "TEXT \u{00B7} READ AND SENT",
            (FileKind::Picture, TaskKind::File) => {
                "PICTURES \u{00B7} NOT FILED: A PICTURE IS NOT A NOTE"
            }
            (FileKind::Picture, _) => "PICTURES \u{00B7} NOT SENT FOR THIS TASK",
            (FileKind::Other, TaskKind::File) => "OTHER \u{00B7} LINKED BY NAME, NEVER READ",
            (FileKind::Other, _) => "OTHER \u{00B7} LEFT OUT, WITH THE REASON ON THE ROW",
        }
    }
}

/// One file the window holds: what it is, what can be done with it for the task, and what the
/// model said about it.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub kind: FileKind,
    /// Why the file is left out of the task's requests, on the row in the dim colour. `None`
    /// when it takes part.
    pub why: Option<String>,
    pub ticked: bool,
    /// The text, when it is UTF-8 text within [`Limits::rewrite_bytes`]: a rewrite sends it and its
    /// review edits it. `None` for a larger file or another encoding.
    pub text: Option<String>,
    pub bom: bool,
    /// The first 1,200 bytes of the text, for a digest; empty for a picture or a file not read.
    pub sample: String,
    /// The SHA-256 of the whole file's bytes, when the window read them: what a row's "the same
    /// as …" compares (D-332). `None` for a picture, another kind, a file too large for
    /// the window, and one that could not be read — none of them is marked.
    pub digest: Option<[u8; 32]>,
    /// The first `# ` heading of the text, without its marker.
    pub heading: Option<String>,
    /// What the model filed it as, and where.
    pub title: Option<String>,
    /// The title is words the model gave or the owner typed, not the file's own heading or
    /// name: on "Copy them in" and "Move them in" the copy is named from it ([`CopyName`]).
    pub title_names: bool,
    pub sections: Vec<String>,
    /// A picture or other file the model placed with a text file (by its place in the window).
    pub with: Option<usize>,
    /// A Rewrite run takes 20 files: while twenty are ticked, the others say so on their row.
    pub over_limit: bool,
    /// The limit unticked it, not the owner: another task ticks it again.
    pub limited: bool,
    /// The file's dominant line ending, as a rewrite writes its result back with it.
    pub eol: String,
    /// Its date of last change, `YYYY-MM-DD`, in the digest.
    pub modified: Option<String>,
    /// The library already lists it: File them shows it, never ticked, never sent; the other
    /// tasks take it like any file (a note of the library is what they work on, pictures plan
    /// 4.2).
    pub already: bool,
    /// The run wrote it (a split's plan was written, a rewrite went in).
    pub done: bool,
    /// The window's limits, as its reason says them (D-203).
    pub limits: Limits,
    /// Write notes: what the engine said the picture is sent as.
    pub measure: crate::notes_task::Measure,
    /// Its thumbnail, as the engine made it, decoded and made small (RGBA, width, height).
    pub thumb: Option<(Vec<u8>, u32, u32)>,
}

impl FileEntry {
    /// Why this file takes no part in `task`, on top of what `task_add` found.
    pub fn reason_for(&self, task: TaskKind) -> Option<String> {
        match task {
            TaskKind::Notes => crate::notes_task::reason(self, &self.measure),
            // Filed already: "Move the notes…" is the way to put it elsewhere.
            TaskKind::File if self.already => Some("already in the library".to_string()),
            // A PDF, a Word file, an archive: never read, but its name is a link like any other.
            // A picture is never a library entry of its own (D-204): not filed, not sent.
            TaskKind::File => match self.kind {
                FileKind::Picture => Some(PICTURE_NOT_FILED.to_string()),
                _ => None,
            },
            TaskKind::Split => match self.kind {
                FileKind::Text => None,
                FileKind::Picture => Some("a picture: not sent for this task".to_string()),
                FileKind::Other => self.why.clone(),
            },
            TaskKind::Rewrite | TaskKind::Parts => match self.kind {
                FileKind::Text => {
                    if self.over_limit {
                        return Some(if task == TaskKind::Parts {
                            "only 200 notes a run".into()
                        } else {
                            format!("only {} files a run", self.limits.rewrite_files)
                        });
                    }
                    if self.text.is_none()
                        || (task == TaskKind::Parts && self.size > self.limits.rewrite_bytes as u64)
                    {
                        if self.size as usize > self.limits.rewrite_bytes {
                            Some(format!(
                                "too long for one request: {} KB of {} KB",
                                self.size.div_ceil(1000),
                                self.limits.rewrite_bytes / 1000
                            ))
                        } else {
                            Some("not UTF-8: save it as UTF-8 first".to_string())
                        }
                    } else {
                        None
                    }
                }
                FileKind::Picture => Some("a picture: not sent for this task".to_string()),
                FileKind::Other => self.why.clone(),
            },
        }
    }

    /// Whether it is ticked and takes part.
    pub fn takes_part(&self, task: TaskKind) -> bool {
        self.ticked && self.reason_for(task).is_none()
    }

    /// Whether it could take a place of a rewrite's twenty: a text file with nothing else
    /// keeping it out.
    fn can_be_rewritten(&self) -> bool {
        self.kind == FileKind::Text && self.text.is_some() && self.why.is_none() && !self.done
    }
}

/// What a run of "Copy them in" did, for its toast: "2 copied with 3 pictures, 1 linked where it
/// is".
pub fn copied_text(
    plan: &[mdedit_core::moves::copy_in::Planned],
    written: &mdedit_core::moves::copy_in::Written,
) -> String {
    use mdedit_core::moves::copy_in::Copy;
    let new = plan
        .iter()
        .filter(|p| matches!(p.copy, Copy::New { .. }))
        .count();
    let there = plan
        .iter()
        .filter(|p| matches!(p.copy, Copy::There { .. }))
        .count();
    let stays = plan
        .iter()
        .filter(|p| matches!(p.copy, Copy::Stays { .. }))
        .count();
    let pictures = written.pictures.iter().filter(|p| p.created).count();
    let mut parts: Vec<String> = Vec::new();
    if new > 0 {
        parts.push(match pictures {
            0 => format!("{new} copied in"),
            1 => format!("{new} copied in with 1 picture"),
            n => format!("{new} copied in with {n} pictures"),
        });
    }
    if there > 0 {
        parts.push(format!("{there} already there"));
    }
    if stays > 0 {
        parts.push(format!("{stays} linked where it is"));
    }
    parts.join(", ")
}

/// The footer's warning on "Move them in" (pictures plan 4.3): the library's notes that link to
/// a moved file are rewritten, and nothing else on the disk is looked for.
pub const MOVE_WARNING: &str =
    "Moved in: files outside the library that link to them will not find them.";

/// What a run of "Move them in" did, for its toast: "2 moved in with 3 pictures, 1 copied (on
/// another drive: copied), 1 library note now leads to its copy".
pub fn moved_text(
    plan: &[mdedit_core::moves::copy_in::Planned],
    mp: &mdedit_core::moves::copy_in::MovePlan,
    out: &mdedit_core::moves::copy_in::MoveOut,
) -> String {
    use mdedit_core::moves::copy_in::Copy;
    let gone = |p: &std::path::Path| {
        out.removed
            .iter()
            .any(|r| mdshared_app::paths::same_path(r, p))
    };
    let filed: Vec<_> = plan
        .iter()
        .filter(|p| !matches!(p.copy, Copy::Stays { .. }))
        .collect();
    let moved = filed.iter().filter(|p| gone(&p.from)).count();
    let pictures = out
        .removed
        .iter()
        .filter(|r| {
            !plan
                .iter()
                .any(|p| mdshared_app::paths::same_path(&p.from, r))
        })
        .count();
    let copied: Vec<_> = filed.iter().filter(|p| !gone(&p.from)).collect();
    let stays = plan.len() - filed.len();
    let mut parts: Vec<String> = Vec::new();
    if moved > 0 {
        parts.push(match pictures {
            0 => format!("{moved} moved in"),
            1 => format!("{moved} moved in with 1 picture"),
            n => format!("{moved} moved in with {n} pictures"),
        });
    }
    if !copied.is_empty() {
        // Each file's own reason, so none is taken for another's (Fable's review of C2, nit):
        // one sentence when they share it, else the first few by name.
        let why = |p: &std::path::Path| {
            mp.why_stays(p)
                .map(str::to_string)
                .or_else(|| {
                    out.failures
                        .iter()
                        .find(|(f, _)| mdshared_app::paths::same_path(f, p))
                        .map(|(_, w)| w.clone())
                })
                .unwrap_or_else(|| "copied".to_string())
        };
        let whys: Vec<String> = copied.iter().map(|p| why(&p.from)).collect();
        if whys.iter().all(|w| *w == whys[0]) {
            parts.push(format!("{} copied, not moved ({})", copied.len(), whys[0]));
        } else {
            const NAMED: usize = 3;
            let mut named: Vec<String> = copied
                .iter()
                .zip(&whys)
                .take(NAMED)
                .map(|(p, w)| {
                    let name = p.from.file_name().unwrap_or_default().to_string_lossy();
                    format!("{name} ({w})")
                })
                .collect();
            if copied.len() > NAMED {
                named.push(format!("{} more", copied.len() - NAMED));
            }
            parts.push(format!(
                "{} copied, not moved: {}",
                copied.len(),
                named.join("; ")
            ));
        }
    }
    if stays > 0 {
        parts.push(format!("{stays} linked where it is"));
    }
    match out.relinked.len() {
        0 => {}
        1 => parts.push("1 library note now leads to its copy".to_string()),
        n => parts.push(format!("{n} library notes now lead to the copies")),
    }
    parts.join(", ")
}

/// Why File them leaves a picture out (D-204). Write notes, which puts pictures inside notes,
/// is not built yet; until it is, the row says only that it is not filed, and why.
pub const PICTURE_NOT_FILED: &str = "not filed: a picture is not a note of its own";

/// What the saved prompts' place says when the task has none (finding 18): the same words for
/// every task, with the line that gives a prompt its kind where the task has one.
pub fn prompts_empty(task: TaskKind) -> String {
    let kind = match task {
        TaskKind::Notes => Some("notes"),
        TaskKind::File => Some("file"),
        TaskKind::Split => Some("split"),
        TaskKind::Parts => Some("parts"),
        TaskKind::Rewrite => None,
    };
    let at = "Settings \u{203A} AI \u{203A} Saved prompts \u{203A} Edit";
    match kind {
        Some(k) => format!(
            "None of this kind yet. Add one in {at}, with the line \u{201c}kind: {k}\u{201d}."
        ),
        None => format!("None of this kind yet. Add one in {at}."),
    }
}

/// Why "Add N to the library" cannot be pressed with no group chosen.
pub const CHOOSE_GROUP: &str = "Choose the group the files go to first.";
/// The line under the title: what is read and where it goes. The window opens none of the files
/// in a tab; other tabs may well be open (finding 17).
pub const HEADER_UNDER: &str =
    "The files are read where they are, and sent only to the provider you chose.";

/// What the footer says when Edit each is run with nothing in the box (audit 4, B14).
pub const REWRITE_NEEDS_INSTRUCTION: &str =
    "Edit each needs an instruction: type one, or pick a saved prompt.";

/// The window's limits, from Settings › AI tasks (D-203, D-214): the most text one rewrite takes,
/// the most files one rewrite run takes, and the most files one "File them" request takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub rewrite_bytes: usize,
    pub rewrite_files: usize,
    pub batch: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        use mdedit_core::prefs as p;
        Limits {
            rewrite_bytes: p::AI_REWRITE_KB_DEFAULT * 1000,
            rewrite_files: p::AI_REWRITE_FILES_DEFAULT,
            batch: p::AI_TASK_BATCH_DEFAULT,
        }
    }
}

impl Limits {
    pub fn of(prefs: &mdedit_core::prefs::Prefs) -> Limits {
        Limits {
            rewrite_bytes: prefs.ai_rewrite_kb.saturating_mul(1000),
            rewrite_files: prefs.ai_rewrite_files.max(1),
            batch: prefs.ai_task_batch.max(1),
        }
    }
}
/// The most text a file may hold to be read into the window at all.
pub const ADD_MAX: u64 = 8 * 1024 * 1024;
/// The most files one folder added to the window brings in: a folder is walked whole, so a drive
/// with a million files in it cannot fill the window (D-247).
pub const FILES_MAX: usize = 2_000;
/// More new files than this, and a folder add asks before anything goes in (D-249, the owner):
/// "ask before anything is in ... otherwise ask above 200."
pub const ASK_FILES: usize = 200;
/// The first bytes of a text a digest sends.
pub const DIGEST_BYTES: usize = 1200;
/// The most a model's title takes.
pub const TITLE_MAX: usize = 120;
/// The type size of the title being typed on a row of the plan.
pub const TITLE_FIELD_SIZE: f32 = 12.5;
/// The most sections one file takes.
pub const SECTIONS_MAX: usize = 3;

/// The picture extensions (the list image paste uses).
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];

/// Extensions that are a kind of file, never text: not read at all.
pub fn other_reason(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "pdf" => "PDF: this task needs text",
        "doc" | "docx" | "odt" | "rtf" => "Word document: save it as text or Markdown first",
        "xls" | "xlsx" | "ods" | "csv" => "Spreadsheet: save it as text or Markdown first",
        "ppt" | "pptx" | "odp" => "Presentation: save it as text or Markdown first",
        "zip" | "rar" | "7z" | "gz" | "bz2" | "xz" | "tar" | "iso" => "an archive: not a text file",
        "exe" | "dll" | "so" | "dylib" | "bin" | "msi" | "app" => "a program: not a text file",
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" => {
            "a sound or video file: not a text file"
        }
        "psd" | "ai" | "blend" | "db" | "sqlite" | "ttf" | "otf" | "woff" | "woff2" => {
            "not a text file"
        }
        _ => return None,
    })
}

/// The first `# ` heading of `text`, without its marker.
pub fn first_heading(text: &str) -> Option<String> {
    text.lines()
        .find(|l| l.starts_with("# "))
        .map(|l| l.trim_start_matches("# ").trim().to_string())
        .filter(|s| !s.is_empty())
}

/// A name as a title or section takes it: one line, no control characters, `max` characters.
pub fn clean_name(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    let mut out = String::new();
    let mut n = 0;
    for c in line.chars() {
        if c.is_control() {
            continue;
        }
        if n == max {
            break;
        }
        out.push(c);
        n += 1;
    }
    out.trim().to_string()
}

/// A section path a model returned: at most [`SECTIONS_MAX`] names, each cleaned for a folder,
/// empty ones dropped.
pub fn clean_sections(list: &[String]) -> Vec<String> {
    list.iter()
        .map(|s| clean_name(s, 64))
        .filter(|s| !s.is_empty())
        .take(SECTIONS_MAX)
        .map(|s| section_folder(&s))
        .filter(|s| !s.is_empty())
        .collect()
}

/// A cleaned section is one portable path component, including on filesystems with a byte limit.
fn section_folder(section: &str) -> String {
    use mdedit_core::moves::copy_in::NAME_MAX_BYTES;
    let mut folder = mdshared_app::library::folder_name(section);
    if folder.len() > NAME_MAX_BYTES {
        let end = folder.floor_char_boundary(NAME_MAX_BYTES);
        folder.truncate(end);
    }
    folder
}

pub fn typed_section(text: &str) -> Vec<String> {
    let section = clean_name(text, 64);
    if section.is_empty() {
        Vec::new()
    } else {
        vec![section_folder(&section)]
    }
}

/// The title a file gets when the model names none: its first heading, else its name without
/// its extension.
pub fn default_title(file: &FileEntry) -> String {
    file.heading.clone().unwrap_or_else(|| {
        Path::new(&file.name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.name.clone())
    })
}

/// What a copy File them makes is named (phase 5): from the title, or the file's own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyName {
    /// The file's own name, by the rules of "Copy them in" (`-2` and on, the same bytes linked):
    /// the files are linked, the title is the file's own heading or name, or the file stays.
    Own,
    /// Named from its title.
    Named(String),
    /// The title gives no file name (no letter or digit in it): the file's own name, and the
    /// row says so.
    NoName,
    /// The requested copy cannot be made under this name. The row gives the reason.
    Refused { name: String, why: String },
}

/// Why a copy's name is refused, as its row says it. `other` names the earlier row's file whose
/// copy takes the name.
pub fn refused_why(name: &str, fault: &NameFault, other: Option<&str>) -> String {
    match (fault, other) {
        (NameFault::TakenByRun(_), Some(other)) => {
            format!("not copied: {name} is the name of {other}'s copy \u{00B7} F2 renames it")
        }
        (NameFault::NotAName, _) => {
            format!("not copied: {name} cannot be a file's name \u{00B7} F2 renames it")
        }
        _ => format!("not copied: a file named {name} is in the folder \u{00B7} F2 renames it"),
    }
}

/// The approved rows or their copy destinations changed before writing.
pub const NAMES_CHANGED: &str =
    "Nothing was added. The filing plan changed. Review the updated rows, then press Add again.";

/// What the row of a copy named from its title says after "copied in" or "moved in".
pub fn copy_name_note(name: &CopyName) -> Option<String> {
    match name {
        CopyName::Named(n) => Some(format!("as {n}")),
        CopyName::NoName => Some("under its own name: the title gives no file name".to_string()),
        CopyName::Own | CopyName::Refused { .. } => None,
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct CopyNames(Vec<(CopyName, Option<PathBuf>, String)>);

impl CopyNames {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn read(&self, stop: &std::sync::atomic::AtomicBool) -> Vec<CopyName> {
        let mut claimed: Vec<(&Path, usize)> = Vec::new();
        self.0
            .iter()
            .enumerate()
            .take_while(|_| crate::app::disk_scan::cancelled(stop).is_ok())
            .map(|(i, (name, target, _))| {
                let (CopyName::Named(name), Some(to)) = (name, target) else {
                    return name.clone();
                };
                let limit = mdedit_core::moves::PATH_MAX_CHARS;
                let why = if to.to_string_lossy().chars().count() > limit {
                    Some(format!(
                        "not copied: path exceeds {limit} characters · F2 renames it"
                    ))
                } else if let Some((_, previous)) = claimed
                    .iter()
                    .find(|(p, _)| mdshared_app::paths::same_path(p, to))
                {
                    Some(refused_why(
                        name,
                        &NameFault::TakenByRun(*previous),
                        Some(&self.0[*previous].2),
                    ))
                } else if std::fs::symlink_metadata(to).is_ok() {
                    Some(refused_why(name, &NameFault::There, None))
                } else {
                    claimed.push((to, i));
                    None
                };
                why.map_or_else(
                    || CopyName::Named(name.clone()),
                    |why| CopyName::Refused {
                        name: name.clone(),
                        why,
                    },
                )
            })
            .collect()
    }
}

/// The title the owner typed on File them's plan (F2), in a field wired as the window's others.
#[derive(Clone, Debug)]
pub struct TitleEdit {
    /// The file whose title it is, by its place in the window.
    pub row: usize,
    pub field: TextField,
    initial_text: String,
}

// ---- destinations -----------------------------------------------------------------------------------

/// Where a task's files go: a group of the library, a new one, or decided on each plan card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DestChoice {
    Group(usize),
    New(String),
    Decide,
}

/// A group the window can file into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub file: PathBuf,
    pub home: PathBuf,
}

// ---- the window's state -----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hit {
    Card,
    Field,
    Prompt(usize),
    /// An example shown while the task has no saved prompt (`examples`).
    Example(usize),
    Kind(TaskKind),
    /// "Add": opens the Add menu.
    AddFiles,
    /// An item of the open Add menu.
    AddItem(usize),
    File(usize),
    Body,
    Dest,
    PartsSource,
    PartsTake(bool),
    Section,
    /// The name of a new group being typed.
    NewGroupField,
    /// The title being typed on a row of File them's plan (F2).
    TitleField,
    /// The title at the right of a placed row on File them's plan: a click types it anew, as F2.
    Title(usize),
    /// A side of File them's THE FILES switch (D-209).
    FilesGo(mdedit_core::prefs::FilesGo),
    /// An item of the open destination list.
    DestItem(usize),
    ShowSent,
    Primary,
    Cancel,
    /// The question a big folder add asks: add the files, or leave them out (D-249).
    AskAdd,
    AskLeave,
    OpenSettings,
    Track,
    Thumb,
    /// Write notes' Options button, and its popover's lines.
    Options,
    HowMany(mdedit_core::notes_ai::HowMany),
    Tick(crate::notes_task::Tick),
    /// A look request failed: send the failed ones again, or go on without them.
    TryAgain,
    GoOn,
    /// The ground of the Options popover and of the destination menu: a click there does
    /// nothing, keeps it open, and reaches nothing under it (a disabled line of the menu).
    Popover,
    /// The prompt history's button at the right end of the instruction box (D-312).
    HistoryButton,
    /// A line of the open history list.
    HistoryRow(usize),
    /// "Save this one…" and "Clear this list", under the list.
    HistorySave,
    HistoryClear,
    /// The open list's own ground.
    HistoryList,
}

impl Hit {
    /// Part of the open prompt history: its button, its lines, its links or its ground.
    pub fn is_history(self) -> bool {
        matches!(
            self,
            Hit::HistoryButton
                | Hit::HistoryRow(_)
                | Hit::HistorySave
                | Hit::HistoryClear
                | Hit::HistoryList
        )
    }
}

// ---- the prompt history (D-312) ----------------------------------------------------------------

/// The history's button at the right end of the instruction box.
pub const HISTORY_BUTTON_W: f32 = 32.0;
/// The open list's heading, each line, and its foot ("Save this one…", "Clear this list").
pub const HISTORY_HEAD_H: f32 = 26.0;
pub const HISTORY_ROW_H: f32 = 28.0;
pub const HISTORY_FOOT_H: f32 = 30.0;
/// At this window width and under it the list says no dates.
pub const HISTORY_NO_DATES_W: f32 = 600.0;

/// Where the open list goes and which of its lines it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HistoryPlace {
    pub rect: Rect,
    /// The first line shown.
    pub first: usize,
    /// How many lines are shown from `first`: all of them when the window has room.
    pub rows: usize,
}

/// Where the open list goes: under the box and as wide as it, or above it when the window has
/// room for all of it only there. When neither side has room for every line, the side with more
/// room shows as many as fit, from `top` (clamped), and the list stays inside the window, so its
/// heading and its foot are always seen. It always shows one line at least: in a window too
/// short even for that (only below the 520 x 360 minimum) it is kept inside the window, over
/// the box if it must. `lines` is how many instructions it lists.
pub fn history_place(field: Rect, lines: usize, top: usize, win_h: f32) -> HistoryPlace {
    let foot = if lines == 0 {
        0.0
    } else {
        9.0 + HISTORY_FOOT_H
    };
    let fixed = 8.0 + HISTORY_HEAD_H + foot;
    let below = field.bottom() + 4.0;
    let room_below = win_h - 8.0 - below;
    let room_above = field.y - 4.0 - 8.0;
    let fits = |room: f32| {
        let n = ((room - fixed) / HISTORY_ROW_H).floor();
        if n.is_finite() && n > 0.0 {
            n as usize
        } else {
            0
        }
    };
    // "Nothing yet" takes the room of one line.
    let want = lines.max(1);
    let (under, rows) = match (fits(room_below), fits(room_above)) {
        (b, _) if b >= want => (true, want),
        (_, a) if a >= want => (false, want),
        (b, a) if b >= a => (true, b),
        (_, a) => (false, a),
    };
    let rows = if lines == 0 { 1 } else { rows.clamp(1, lines) };
    let h = fixed + rows as f32 * HISTORY_ROW_H;
    let y = if under { below } else { field.y - 4.0 - h };
    let y = y.min(win_h - 8.0 - h).max(8.0);
    let first = if lines == 0 { 0 } else { top.min(lines - rows) };
    HistoryPlace {
        rect: Rect::new(field.x, y, field.w, h),
        first,
        rows: if lines == 0 { 0 } else { rows },
    }
}

/// The first line to show so that line `sel` is among the `rows` shown from `top`.
pub fn history_keep(top: usize, sel: usize, rows: usize) -> usize {
    if sel < top {
        sel
    } else if rows > 0 && sel >= top + rows {
        sel + 1 - rows
    } else {
        top
    }
}

/// The list's scroll and the places the last draw put its rows.
#[derive(Clone, Debug, Default)]
pub struct ListState {
    pub scroll: f32,
    pub view: f32,
    pub content: f32,
    pub area: Rect,
    /// The mouse on the list's scroll bar, the toolkit's `BarPointer`: a thumb taken, a track
    /// that pages once and, held, repeats.
    pub bar: BarPointer,
}

impl ListState {
    pub fn max_scroll(&self) -> f32 {
        (self.content - self.view).max(0.0)
    }

    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).clamp(0.0, self.max_scroll());
    }

    /// The track and thumb, as last drawn.
    pub fn bar(&self) -> Option<(Rect, Rect)> {
        scrollbar(self.area, self.content, self.view, self.scroll)
    }
}

/// One line of the window's Add menu (D-207): an open tab's file, by name, the one in front
/// first; then "Files…", the file dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddItem {
    Tab {
        path: PathBuf,
        name: String,
        /// The document in front.
        front: bool,
    },
    Files,
}

impl AddItem {
    pub fn label(&self) -> String {
        match self {
            AddItem::Tab { name, front, .. } if *front => format!("{name} \u{00B7} in front"),
            AddItem::Tab { name, .. } => name.clone(),
            AddItem::Files => "Files\u{2026}".to_string(),
        }
    }
}

pub struct TaskScreen {
    /// Which window this is: a review kept from one window is never applied to another's files
    /// (audit 4, B4). Set by the app when it opens the window; 0 in a test that makes one.
    pub id: u64,
    pub filing: bool,
    pub refused_drop: bool,
    pub task: TaskKind,
    pub files: Vec<FileEntry>,
    pub parts: PartsState,
    /// The groups read when the window opened; a new group is added when it is made.
    pub groups: Vec<Group>,
    pub dest: DestChoice,
    pub list: ListState,
    pub instruction: TextField,
    pub field_inputs: Box<[FieldInput; 4]>,
    /// The name of a new group being typed.
    pub new_group: Option<TextField>,
    /// The field the keyboard is in.
    pub focus: Focus,
    /// The section the files are filed under (File them): a heading path, one name.
    pub section: TextField,
    /// The saved prompts of the current task's kind.
    pub prompts: Vec<mdedit_core::ai::SavedPrompt>,
    pub prompt_sel: Option<usize>,
    /// How far the saved prompts are scrolled.
    pub prompt_scroll: f32,
    /// The destination list is open.
    pub dest_open: bool,
    /// The Add menu is open, with these lines.
    pub add_open: bool,
    pub add_items: Vec<AddItem>,
    /// The limits it was opened with (D-203), from the settings.
    pub limits: Limits,
    /// Where the files came from, when the window was opened from a row of the Notes pane
    /// (pictures plan 4.2); said in the header, and forgotten when a file is added.
    pub from: Option<String>,
    /// What File them does with the files (THE FILES, D-209), from the settings.
    pub files_go: mdedit_core::prefs::FilesGo,
    /// The library's folder: a file inside it is linked where it is, whatever THE FILES says.
    pub library: PathBuf,
    pub dest_hot: Option<usize>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub hits: Vec<(Hit, Rect)>,
    /// Where the line over the list's foot (a notice, or a question with its buttons) was last
    /// drawn, and how many lines of words it holds: the list ends above it.
    pub foot: Option<(Rect, usize)>,
    /// What the footer says about the run: bytes, requests, the provider.
    pub via: String,
    /// The model's answers have been read and the rows show where each file goes.
    pub planned: bool,
    /// What each file's copy is named on the plan face, by its place (phase 5): made by
    /// The last destination check, empty when no copy is named.
    pub copy_names: Vec<CopyName>,
    /// The title being typed on the plan face (F2), if any: `Focus::Title` is in it.
    pub title_edit: Option<TitleEdit>,
    /// The placed row last pressed on the plan face: F2 renames it when the pointer is on no row.
    pub title_row: Option<usize>,
    /// The instruction the plan of File them was made with: the run's record keeps it, not what
    /// the box says when the plan is applied (review of #47, 6).
    pub plan_instruction: String,
    /// A request is out: what it is for.
    pub asking: Option<Asking>,
    /// Edit each's request for the file after the one in front, out while that one is asked
    /// for or reviewed (D-326).
    pub ahead: Option<Ahead>,
    /// A request asked ahead came back rate-limited: this window asks one file at a time from
    /// then on, as it did before D-326.
    pub ahead_off: bool,
    /// Edit each: how many files the window held when its button was last pressed. The run
    /// takes only those, ahead and in front; a file added during the run waits for the next
    /// press (review of #54, 1). Files are only ever added at the end.
    pub run_len: Option<usize>,
    /// The request in front was asked ahead and became the window's at its file's turn, before
    /// its answer came: a rate limit on it falls back as one that came before its turn does
    /// (review of #54, 8).
    pub promoted: Option<u64>,
    /// A request asked ahead was dropped since the button was last pressed (another
    /// instruction, connection or next file): nothing more is asked ahead until the next press,
    /// so a press spends at most one request ahead for nothing (review of #54, 16).
    pub ahead_spent: bool,
    /// Edit each's run came to send its next request while Settings was open: nothing was
    /// sent, and the run goes on when Settings closes, with the connection settled on (review
    /// of #54, 2).
    pub settings_held: bool,
    /// "File them"'s batches still to send, and the answers read so far.
    pub batch_queue: Vec<Vec<usize>>,
    pub answers: Vec<(Vec<usize>, Filing)>,
    /// Why the window cannot run: the reason on the footer.
    pub blocked: Option<String>,
    /// A change of what the window shows.
    pub tick: u64,
    pub caret_on: bool,
    pub scale: f32,
    pub win: (f32, f32),
    pub files_row: bool,
    /// Set by the window's part from the settings: the connection is not off.
    pub ai_on: bool,
    /// A run of Split them from this window has opened its note: the later runs open none, so
    /// a split over several files is one tab, not one per file.
    pub split_opened: bool,
    /// Write notes' options, as the settings keep them.
    pub notes: mdedit_core::prefs::NotesOptions,
    /// The Options popover is open.
    pub options_open: bool,
    /// The `prepare` request out, and the files it measures, by their place in the window.
    pub prepare: Vec<(u64, Vec<usize>)>,
    /// Write notes' run: the looks, then the arrange.
    pub notes_run: Option<crate::notes_task::Run>,
    /// Why no picture can be sent with this connection (an older engine, a CLI that takes none).
    pub pictures_refused: Option<String>,
    /// Write notes' "What is sent", open over the window (pictures plan 13).
    pub sent: Option<crate::sent_card::SentCard>,
    /// This window says, above its button, that a picture is sent whole: the first window ever
    /// of Write notes with pictures and the AI on (pictures plan 13).
    pub whole_note: bool,
    /// Write notes: Cancel or Esc has said once that closing throws the kept plan away.
    pub close_warned: bool,
    /// Esc has said once that closing drops what the window holds; the next Esc closes. Any
    /// other key or click takes the warning back.
    pub esc_warned: bool,
    /// A second click on the same task drops the plan, the first only warns.
    pub switch_warned: Option<TaskKind>,
    /// The read-only tab "Show what is sent" opened, while the window waits behind it: closing
    /// that tab brings the window back.
    pub sent_tab: Option<u64>,
    /// What the window has to say about the last thing done in it ("Choose the group…",
    /// "Stopped."): drawn in the window, over the foot of the list, while it is open, instead
    /// of a toast far from it. Taken away by the next key or click.
    pub notice: Option<String>,
    /// A folder being walked and read on its own thread, by its name: the window says "Reading
    /// <name>…" over the foot of the list while it runs, and Esc stops it (D-248).
    pub reading: Option<String>,
    /// A folder add of more than [`ASK_FILES`] new files, waiting for the owner: the question
    /// over the foot of the list, with "Add them" and "Leave them out" (D-249). The files are
    /// held by the window and nothing has gone in yet.
    pub ask: Option<String>,
    /// The prompt history (D-312): kept for this window (the setting is on and there is a
    /// settings folder), so the box has its button.
    pub history_on: bool,
    /// The history list is open under the box.
    pub history_open: bool,
    /// The open list's lines: the task's last instructions run, newest first, read from the file
    /// when the list opened.
    pub history: Vec<mdedit_core::prompt_history::Entry>,
    /// The line the keys are on: what Enter fills the box with, Delete takes out and "Save this
    /// one…" saves. The pointer only lights a line up (`hover`); it never moves this.
    pub history_sel: Option<usize>,
    /// The first line shown when the window has no room for all of them, and how many the last
    /// draw had room for: the keys and the wheel move through the rest.
    pub history_top: usize,
    pub history_rows: usize,
    /// The wheel's movement not yet a whole line, in logical px.
    pub history_wheel: f32,
    /// The moment the list opened and the local clock's offset from UTC in minutes: its dates
    /// are told from them.
    pub history_now: (i64, i32),
}

/// Edit each's request for the next file, sent while the file in front is asked for or
/// reviewed (D-326). Its answer is held until its turn: never shown, never written before it.
#[derive(Clone, Debug)]
pub struct Ahead {
    /// The request, as the window shows it once its turn comes.
    pub asking: Asking,
    /// The file as it was read for the request. Its row takes it at its turn, and its review is
    /// checked against these bytes: a file changed on disk since is refused as any other.
    pub fresh: FileEntry,
    /// What it was asked with besides the file: the connection, the model, the effort and the
    /// instruction. When these differ at its turn, the answer is dropped and the file asked
    /// again.
    pub with: String,
    /// The engine's answer once it came: the text, or the error's kind and message.
    pub answer: Option<Result<String, (String, String)>>,
    /// A rate limit's wait, when the provider said one: until then its file's turn does not
    /// ask again into the same limit (review of #54, 9).
    pub retry_at: Option<std::time::Instant>,
}

/// A request in flight from the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Asking {
    pub request: u64,
    /// The task that asked: the answer is read as this task's, whatever the window shows now
    /// (audit 4, B5).
    pub task: TaskKind,
    pub what: String,
    pub chars: usize,
    pub index: usize,
    pub prompt: String,
    /// The batch's file places, in the order of its ids.
    pub batch: Vec<usize>,
}

impl TaskScreen {
    pub fn new(
        task: TaskKind,
        groups: Vec<Group>,
        dest: DestChoice,
        prompts: Vec<mdedit_core::ai::SavedPrompt>,
        via: String,
    ) -> TaskScreen {
        TaskScreen {
            id: 0,
            task,
            files: Vec::new(),
            parts: PartsState::default(),
            groups,
            dest,
            list: ListState::default(),
            // Ctrl+Z undoes what was typed in the box, not the document behind the window.
            instruction: crate::ui::undoable_field(),
            field_inputs: Box::new(std::array::from_fn(|_| {
                FieldInput::new().labels(EditLabels::ENGLISH)
            })),
            new_group: None,
            focus: Focus::Instruction,
            section: TextField::new(),
            prompts,
            prompt_sel: None,
            prompt_scroll: 0.0,
            dest_open: false,
            add_open: false,
            add_items: Vec::new(),
            limits: Limits::default(),
            from: None,
            files_go: mdedit_core::prefs::FilesGo::default(),
            library: PathBuf::new(),
            dest_hot: None,
            hover: None,
            pressed: None,
            hits: Vec::new(),
            foot: None,
            via,
            planned: false,
            copy_names: Vec::new(),
            title_edit: None,
            title_row: None,
            plan_instruction: String::new(),
            asking: None,
            ahead: None,
            ahead_off: false,
            run_len: None,
            promoted: None,
            ahead_spent: false,
            settings_held: false,
            batch_queue: Vec::new(),
            answers: Vec::new(),
            blocked: None,
            tick: 0,
            caret_on: false,
            scale: 1.0,
            win: (1280.0, 800.0),
            files_row: false,
            split_opened: false,
            ai_on: false,
            notes: mdedit_core::prefs::NotesOptions::default(),
            options_open: false,
            prepare: Vec::new(),
            notes_run: None,
            pictures_refused: None,
            sent: None,
            whole_note: false,
            close_warned: false,
            esc_warned: false,
            switch_warned: None,
            sent_tab: None,
            notice: None,
            reading: None,
            ask: None,
            history_on: false,
            filing: false,
            refused_drop: false,
            history_open: false,
            history: Vec::new(),
            history_sel: None,
            history_top: 0,
            history_rows: 0,
            history_wheel: 0.0,
            history_now: (0, 0),
        }
    }

    /// The line over the list's foot for a folder being read: "Reading <name>…", or `None` when
    /// none is (D-248).
    pub fn reading_line(&self) -> Option<String> {
        self.reading
            .as_ref()
            .map(|name| format!("Reading {name}\u{2026}"))
    }

    /// The bar's line for the question: the question, and a read that goes on beside it while
    /// the question still stands (D-250).
    pub fn ask_line(&self) -> Option<String> {
        let ask = self.ask.clone().or_else(|| {
            self.parts.peers.as_ref().map(|offer| {
                format!(
                    "Add the other {} of {} to file into?",
                    parts_state::note_count(offer.paths.len()),
                    offer.group,
                )
            })
        })?;
        Some(match self.reading_line() {
            Some(reading) => format!("{ask} {reading}"),
            None => ask,
        })
    }

    pub fn has_offer(&self) -> bool {
        self.ask.is_some() || self.parts.peers.is_some()
    }

    pub fn has_plan(&self) -> bool {
        match self.task {
            TaskKind::File => self.planned,
            TaskKind::Notes => self
                .notes_run
                .as_ref()
                .is_some_and(|r| r.arranged.is_some()),
            TaskKind::Parts => self.parts.ready.is_some(),
            _ => false,
        }
    }

    /// An earlier "Stopped…" is taken away by a later add that stopped nowhere (D-248).
    pub fn clear_stopped_note(&mut self) {
        if self
            .notice
            .as_deref()
            .is_some_and(|n| n.starts_with("Stopped"))
        {
            self.notice = None;
        }
    }

    /// A request is out: the window keeps what it asked about as it was sent.
    pub fn busy(&self) -> bool {
        self.asking.is_some()
            || self
                .notes_run
                .as_ref()
                .is_some_and(|r| r.looking() || r.arrange.is_some())
    }

    /// Whether the window holds something its owner put in it: a file, or words typed in one of
    /// its fields. Esc says once what closing drops before it closes such a window.
    pub fn holds_setup(&self) -> bool {
        !self.files.is_empty()
            || !self.instruction.text().trim().is_empty()
            || !self.section.text().trim().is_empty()
            || self
                .new_group
                .as_ref()
                .is_some_and(|f| !f.text().trim().is_empty())
    }

    /// What Esc says before it closes a window that holds a setup.
    pub fn esc_warning(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        match self.files.len() {
            0 => {}
            1 => parts.push("the file".to_string()),
            n => parts.push(format!("the {n} files")),
        }
        if !self.instruction.text().trim().is_empty() {
            parts.push("the instruction".to_string());
        }
        match parts.len() {
            0 => "Esc again closes the window, and what is typed in it goes with it.".to_string(),
            1 if self.files.len() <= 1 => format!(
                "Esc again closes the window, and {} in it goes with it.",
                parts[0]
            ),
            _ => format!(
                "Esc again closes the window, and {} in it go with it.",
                parts.join(" and ")
            ),
        }
    }

    /// Takes back what the window said, Esc's warning and the kept plan's with it: the next
    /// Esc or Cancel warns again before it closes.
    pub fn take_back_notice(&mut self) {
        if self.notice.is_some()
            || self.esc_warned
            || self.close_warned
            || self.switch_warned.is_some()
        {
            self.notice = None;
            self.esc_warned = false;
            self.close_warned = false;
            self.switch_warned = None;
            self.tick += 1;
        }
    }

    /// The text field the keyboard is in, when there is one.
    pub fn focused_text(&self) -> Option<&str> {
        match self.focus {
            Focus::Instruction => Some(self.instruction.text()),
            Focus::Section => Some(self.section.text()),
            Focus::NewGroup => self.new_group.as_ref().map(|f| f.text()),
            Focus::Title => self.title_edit.as_ref().map(|e| e.field.text()),
            Focus::None | Focus::TakeFrom | Focus::SourceMode => None,
        }
    }

    pub fn field_area(&self, focus: Focus) -> Option<FieldArea> {
        let (hit, pad, size) = match focus {
            Focus::Instruction => (Hit::Field, 12.0, 13.5),
            Focus::Section => (Hit::Section, 10.0, 12.5),
            Focus::NewGroup => (Hit::NewGroupField, 10.0, 13.0),
            Focus::Title => (Hit::TitleField, 8.0, TITLE_FIELD_SIZE),
            _ => return None,
        };
        let (_, r) = self.hits.iter().find(|(h, _)| *h == hit)?;
        Some(FieldArea::new(
            *r,
            FieldHit {
                area: Rect::new(r.x + pad, r.y, (r.w - 2.0 * pad).max(0.0), r.h),
                face: Face::Ui,
                size,
                scale: self.scale,
            },
        ))
    }

    pub fn field_mut(&mut self, focus: Focus) -> Option<(&mut FieldInput, &mut TextField)> {
        let (i, field) = match focus {
            Focus::Instruction => (0, &mut self.instruction),
            Focus::Section => (1, &mut self.section),
            Focus::NewGroup => (2, self.new_group.as_mut()?),
            Focus::Title => (3, &mut self.title_edit.as_mut()?.field),
            _ => return None,
        };
        Some((&mut self.field_inputs[i], field))
    }

    pub fn cancel_fields(&mut self) {
        let mut changed = false;
        for input in &mut *self.field_inputs {
            changed |= input.is_dragging();
            changed |= input.cancel();
        }
        if changed {
            self.tick += 1;
        }
    }

    /// Write notes: the pictures and the text files that take part, by their place.
    pub fn notes_parts(&self) -> (Vec<usize>, Vec<usize>) {
        let ids = self.taking_part();
        let pictures = ids
            .iter()
            .copied()
            .filter(|&i| self.files[i].kind == FileKind::Picture)
            .collect();
        let texts = ids
            .into_iter()
            .filter(|&i| self.files[i].kind == FileKind::Text)
            .collect();
        (pictures, texts)
    }

    /// Why Write notes cannot be sent now, with both numbers where there are two.
    pub fn notes_blocked(&self) -> Option<String> {
        let (pictures, texts) = self.notes_parts();
        if pictures.is_empty() && texts.is_empty() {
            let texts_ticked = self
                .files
                .iter()
                .any(|f| f.kind == FileKind::Text && f.ticked);
            return Some(if texts_ticked && !self.ai_on {
                "With the AI off only pictures make notes: add a picture, or turn the AI on."
                    .to_string()
            } else {
                // Not the summary's words again: what to do about it (finding 13).
                self.nothing_reason()
            });
        }
        if self.ai_on
            && !pictures.is_empty()
            && let Some(why) = &self.pictures_refused
        {
            return Some(why.clone());
        }
        let text_bytes = texts
            .iter()
            .map(|&i| self.files[i].text.as_ref().map_or(0, String::len))
            .sum();
        let waiting = self.ai_on
            && pictures
                .iter()
                .any(|&i| self.files[i].measure == crate::notes_task::Measure::Waiting);
        crate::notes_task::blocked(pictures.len(), text_bytes, waiting)
    }

    /// Whether the file at `i` is one Edit each's run covers: it was in the window when the
    /// button was pressed (review of #54, 1).
    pub fn in_run(&self, i: usize) -> bool {
        self.run_len.is_none_or(|n| i < n)
    }

    /// The files that take part, by their place in `files`.
    pub fn taking_part(&self) -> Vec<usize> {
        (0..self.files.len())
            .filter(|&i| {
                let f = &self.files[i];
                f.ticked
                    && !f.done
                    && !(self.task == TaskKind::Parts && self.parts.source() == Some(i))
                    && self.reason_of(i).is_none()
            })
            .collect()
    }

    /// Why the file at `i` takes no part: its own reason, or (Write notes) a text file that
    /// this run would not use.
    pub fn reason_of(&self, i: usize) -> Option<String> {
        let f = self.files.get(i)?;
        if let Some(CopyName::Refused { why, .. }) = self.copy_names.get(i)
            && self.task == TaskKind::File
            && self.planned
        {
            return Some(why.clone());
        }
        f.reason_for(self.task).or_else(|| {
            (self.task == TaskKind::Notes && f.kind == FileKind::Text)
                .then(|| self.notes_text_unused())
                .flatten()
                .map(str::to_string)
        })
    }

    /// The name of the earlier row whose bytes are the same as file `i`'s, as its row says it
    /// ("the same as pasta.md"): the first of the set, in the order the rows stand (D-332). The
    /// first of a set has no mark, and neither has a file whose bytes the window never read —
    /// a picture, another kind, one too large, one that could not be read. Derived from the
    /// digests as the rows are drawn, so a file taken out of the window updates the marks.
    pub fn same_as_of(&self, i: usize) -> Option<&str> {
        let made = self.files.get(i)?.digest?;
        self.files[..i]
            .iter()
            .find(|f| f.digest == Some(made))
            .map(|f| f.name.as_str())
    }

    /// Write notes: why the text files are not used now, if they are not. With the AI off the
    /// notes are the pictures' own; with One per picture no request reads the text.
    pub fn notes_text_unused(&self) -> Option<&'static str> {
        if !self.ai_on {
            return Some("not used with the AI off: the pictures alone make the notes");
        }
        let pictures = self
            .files
            .iter()
            .any(|f| f.kind == FileKind::Picture && f.ticked && !f.done && f.takes_part(self.task));
        (self.notes.how_many == mdedit_core::notes_ai::HowMany::PerPicture && pictures)
            .then_some("not used with One per picture: no request reads it")
    }

    /// Why nothing takes part, as the footer says it under "No file takes part." (the
    /// hand-driven run, findings 13 and 16).
    pub fn nothing_reason(&self) -> String {
        if self.files.is_empty() {
            if self.task == TaskKind::Notes {
                "Add pictures or text files: Add\u{2026}, a drop from File Explorer, or Ctrl+V."
                    .to_string()
            } else {
                "Add files: Add\u{2026}, or a drop from File Explorer.".to_string()
            }
        } else {
            "Tick a file to take part, or add one with Add\u{2026}.".to_string()
        }
    }

    /// The requests a run of Write notes makes, its looks and its arrange, as the footer's
    /// summary counts them: a failed request is numbered out of the same count.
    pub fn notes_run_requests(&self, run: &crate::notes_task::Run) -> usize {
        let (pictures, texts) = self.notes_parts();
        run.batches.len()
            + usize::from(crate::notes_task::arranges(
                pictures.len(),
                texts.len(),
                self.notes.how_many,
            ))
    }

    /// The footer's line after a look failed: going on is offered only when there is something
    /// to go on with (review of the task fixes, 3).
    pub fn notes_failed_note(&self, run: &crate::notes_task::Run) -> String {
        let b = run.failed.first().map_or(0, |(b, _)| *b);
        let of = format!(
            "Request {} of {} failed.",
            b + 1,
            self.notes_run_requests(run)
        );
        if run.can_go_on() {
            format!("{of} Try it again, or go on without it.")
        } else {
            format!("{of} Try it again.")
        }
    }

    /// The row of a file the plan face left out because it was unticked: with the AI off
    /// nothing is sent, so it says only that it was unticked (review of the task fixes, 14).
    pub fn left_out_note(&self) -> &'static str {
        if self.ai_on {
            "unticked: not sent"
        } else {
            "unticked"
        }
    }

    /// Whether the file at `i` went in one of File them's requests.
    pub fn was_sent(&self, i: usize) -> bool {
        self.answers.iter().any(|(batch, _)| batch.contains(&i))
    }

    /// Why the primary button cannot be pressed, beside the reasons the footer says already: no
    /// file takes part, or (the plan face) no group to add them to (findings 8 and 16).
    pub fn primary_blocked(&self) -> Option<String> {
        if self.task == TaskKind::Parts {
            return self.parts_blocked();
        }
        if self.planned {
            if self.task == TaskKind::File && self.group().is_none() {
                return Some(CHOOSE_GROUP.to_string());
            }
            if self.count() == 0 {
                return Some("Nothing is placed to add: tick a file the plan places.".to_string());
            }
            return None;
        }
        (self.count() == 0).then(|| self.nothing_reason())
    }

    /// Whether a file has a place on the plan face.
    pub fn is_placed(&self, i: usize) -> bool {
        let Some(f) = self.files.get(i) else {
            return false;
        };
        f.title.is_some() || !f.sections.is_empty() || f.with.is_some()
    }

    /// What the model did not place is left out, unticked, with its row saying so.
    pub fn leave_out_unplaced(&mut self) {
        for i in 0..self.files.len() {
            if !self.is_placed(i) {
                self.files[i].ticked = false;
            }
        }
    }

    /// The files "Add N to the library" writes: those ticked and placed.
    pub fn to_write(&self) -> Vec<usize> {
        self.taking_part()
            .into_iter()
            .filter(|&i| self.is_placed(i))
            .collect()
    }

    /// How many files the button counts.
    pub fn count(&self) -> usize {
        if self.planned {
            self.to_write().len()
        } else {
            self.taking_part().len()
        }
    }

    /// The destination group, when one is chosen.
    pub fn group(&self) -> Option<&Group> {
        match &self.dest {
            DestChoice::Group(i) => self.groups.get(*i),
            _ => None,
        }
    }

    pub fn dest_text(&self) -> String {
        match &self.dest {
            DestChoice::Group(i) => self
                .groups
                .get(*i)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "Choose a group".to_string()),
            DestChoice::New(name) if !name.is_empty() => format!("A new group: {name}"),
            DestChoice::New(_) => "A new group\u{2026}".to_string(),
            DestChoice::Decide => "Decide on the plan".to_string(),
        }
    }

    /// The folder the files go to, beside the destination: `→ library\Recipes\Pasta\`.
    pub fn dest_folder(&self) -> Option<PathBuf> {
        let g = self.group()?;
        Some(mdshared_app::library::note_folder(
            &g.home,
            &typed_section(self.section.text()),
        ))
    }

    /// What THE FILES does to the file at `i` when it is filed, as its row says it on the plan
    /// face: `None` when the files are linked, or the task is not File them.
    pub fn copy_note(&self, i: usize) -> Option<&'static str> {
        use mdedit_core::prefs::FilesGo;
        if self.task != TaskKind::File || self.files_go == FilesGo::Link {
            return None;
        }
        let f = self.files.get(i)?;
        let home = self.group().map(|g| g.home.clone());
        let inside = f.path.ancestors().skip(1).any(|a| {
            (!self.library.as_os_str().is_empty()
                && mdshared_app::paths::same_path(a, &self.library))
                || home.as_ref().is_some_and(|h| {
                    !h.as_os_str().is_empty() && mdshared_app::paths::same_path(a, h)
                })
        });
        Some(if inside {
            "linked where it is: already inside the library's folder"
        } else if self.files_go == FilesGo::Move {
            "moved in"
        } else {
            "copied in"
        })
    }

    /// The folder file `i` is filed in: its section's under the group's home, or, for a file
    /// placed with a text file, that file's. `None` with no group chosen.
    pub fn file_folder(&self, i: usize) -> Option<PathBuf> {
        let g = self.group()?;
        let f = self.files.get(i)?;
        let sections = match f.with.and_then(|w| self.files.get(w)) {
            Some(t) => &t.sections,
            None => &f.sections,
        };
        Some(mdshared_app::library::note_folder(&g.home, sections))
    }

    /// What the last destination check found for this copy.
    pub fn copy_name(&self, i: usize) -> &CopyName {
        self.copy_names.get(i).unwrap_or(&CopyName::Own)
    }

    /// Compute the plan's name candidates without touching disk.
    pub(crate) fn copy_name_inputs(&self) -> CopyNames {
        use mdedit_core::prefs::FilesGo;
        if self.task != TaskKind::File || !self.planned || self.files_go == FilesGo::Link {
            return CopyNames::default();
        }
        CopyNames(
            self.files
                .iter()
                .enumerate()
                .map(|(i, file)| {
                    let copied = self.copy_note(i).is_some_and(|n| !n.starts_with("linked"));
                    let mut target = None;
                    let name = if copied
                        && file.title.is_none()
                        && file.with.is_none()
                        && self.is_placed(i)
                    {
                        CopyName::NoName
                    } else if let Some(title) =
                        file.title.as_deref().filter(|_| file.title_names && copied)
                    {
                        if let Some(name) =
                            mdedit_core::moves::copy_in::name_from_title(title, &file.path)
                        {
                            if file.ticked
                                && !file.done
                                && file.reason_for(self.task).is_none()
                                && self.is_placed(i)
                            {
                                target = self.file_folder(i).map(|dir| dir.join(&name));
                            }
                            CopyName::Named(name)
                        } else {
                            CopyName::NoName
                        }
                    } else {
                        CopyName::Own
                    };
                    (name, target, file.name.clone())
                })
                .collect(),
        )
    }

    pub(crate) fn install_copy_names(&mut self, names: Vec<CopyName>) {
        if self.copy_names != names {
            self.tick += 1;
            self.copy_names = names;
        }
    }

    #[cfg(test)]
    pub fn refresh_copy_names(&mut self) {
        self.install_copy_names(self.copy_name_inputs().read(&Default::default()));
    }

    /// Closes the history list; true when it was open.
    pub fn close_history(&mut self) -> bool {
        let was = self.history_open;
        self.history_open = false;
        self.history_sel = None;
        self.history_top = 0;
        self.history_wheel = 0.0;
        if was {
            self.tick += 1;
        }
        was
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hit_box_at(x, y).map(|(hit, _)| hit)
    }

    pub fn hit_box_at(&self, x: f32, y: f32) -> Option<(Hit, Rect)> {
        let in_list = self.list.area.contains(x, y);
        self.hits
            .iter()
            .rev()
            .find(|(h, r)| {
                r.contains(x, y)
                    && (in_list || !matches!(h, Hit::File(_) | Hit::Title(_) | Hit::TitleField))
            })
            .copied()
    }

    /// Takes the light off a saved prompt or an example: the list under a still pointer has
    /// changed (a switch of task, a scroll), and the row lit is no longer the one under it. The
    /// next move lights the row that is (review of #47, 7).
    pub fn drop_list_hover(&mut self) {
        if matches!(self.hover, Some(Hit::Example(_) | Hit::Prompt(_))) {
            self.hover = None;
            self.tick += 1;
        }
    }

    /// The task changes: what takes part changes with it, and the prompts are of its kind.
    pub fn set_task(&mut self, task: TaskKind) {
        if self.task == task {
            return;
        }
        self.task = task;
        // A saved prompt or an example lit under a still pointer is the old task's row.
        self.drop_list_hover();
        self.cancel_fields();
        for f in &mut self.files {
            if f.limited {
                f.ticked = true;
                f.limited = false;
            }
        }
        self.parts.picker.close();
        self.parts.picker.cancel();
        self.parts.ready = None;
        self.parts.peers = None;
        self.parts.key_focus = false;
        if let Some(run) = self.notes_run.as_mut() {
            run.arranged = None;
        }
        self.reset_filing_plan();
        self.options_open = false;
        self.dest_open = false;
        self.add_open = false;
        self.close_history();
        self.focus = Focus::Instruction;
        self.recount_limit();
        self.tick += 1;
    }

    pub fn reset_filing_plan(&mut self) {
        self.planned = false;
        self.copy_names.clear();
        self.cancel_title_edit();
        self.title_row = None;
        for f in &mut self.files {
            f.title = None;
            f.title_names = false;
            f.sections.clear();
            f.with = None;
        }
    }

    /// A click on file `i`'s row: its tick changes when it can take part and was not written,
    /// and the twenty a rewrite takes are counted again.
    pub fn toggle(&mut self, i: usize) {
        let task = self.task;
        if task == TaskKind::Parts && self.parts.source() == Some(i) {
            return;
        }
        if matches!(self.copy_names.get(i), Some(CopyName::Refused { .. })) {
            return;
        }
        let Some(f) = self.files.get_mut(i) else {
            return;
        };
        if f.reason_for(task).is_some() || f.done {
            return;
        }
        f.ticked = !f.ticked;
        f.limited = false;
        if task == TaskKind::Parts {
            self.blocked = None;
        }
        self.recount_limit();
        // A row unticked frees the name its copy took; one ticked takes it again.
        self.tick += 1;
    }

    /// F2 on a placed row of File them's plan, or a click on its title: the title in a field,
    /// all of it selected. Enter keeps what is typed, Escape leaves the title as it was.
    pub fn start_title_edit(&mut self, i: usize) -> bool {
        if !self.can_edit_title(i) || self.busy() || self.title_edit.is_some() {
            return false;
        }
        let Some(f) = self.files.get(i) else {
            return false;
        };
        let mut field = TextField::new();
        field.set_text(&f.title.clone().unwrap_or_else(|| default_title(f)));
        let initial_text = field.text().to_owned();
        field.select_all();
        self.field_inputs[3].cancel();
        self.title_edit = Some(TitleEdit {
            row: i,
            field,
            initial_text,
        });
        self.title_row = Some(i);
        self.focus = Focus::Title;
        self.notice = None;
        self.tick += 1;
        true
    }

    /// Enter in the title: the row takes the words, cleaned as a model's title is (one line, at
    /// most [`TITLE_MAX`] characters), and its copy's name follows them. Nothing typed gives the
    /// file its own title back, its heading or its name, and its copy its own name.
    pub fn commit_title_edit(&mut self) {
        let Some(edit) = self.title_edit.take() else {
            return;
        };
        self.field_inputs[3].cancel();
        let entered = edit.field.text();
        if entered != edit.initial_text
            && let Some(f) = self.files.get_mut(edit.row)
        {
            let words = clean_name(entered, TITLE_MAX);
            if words.is_empty() {
                f.title = Some(default_title(f));
                f.title_names = false;
            } else if f.title.as_deref() != Some(words.as_str()) {
                f.title = Some(words);
                f.title_names = true;
            }
        }
        self.focus = Focus::Instruction;
        self.tick += 1;
    }

    /// Escape in the title, or a press outside it: the title stays as it was.
    pub fn cancel_title_edit(&mut self) -> bool {
        if self.title_edit.take().is_none() {
            return false;
        }
        self.field_inputs[3].cancel();
        self.focus = Focus::Instruction;
        self.tick += 1;
        true
    }

    pub fn can_edit_title(&self, i: usize) -> bool {
        self.task == TaskKind::File && self.planned && self.is_placed(i) && !self.files[i].done
    }

    /// The row F2 renames: the placed row under the pointer, else the one last pressed, else the
    /// first whose name is refused.
    pub fn title_target(&self, pointer: (f32, f32)) -> Option<usize> {
        let hovered = match self.hit_at(pointer.0, pointer.1) {
            Some(Hit::File(i) | Hit::Title(i)) => Some(i),
            _ => None,
        };
        hovered
            .filter(|&i| self.can_edit_title(i))
            .or(self.title_row.filter(|&i| self.can_edit_title(i)))
            .or_else(|| {
                (0..self.files.len()).find(|&i| {
                    self.can_edit_title(i)
                        && matches!(self.copy_names.get(i), Some(CopyName::Refused { .. }))
                })
            })
    }

    /// A rewrite takes at most [`Limits::rewrite_files`] files. Only the ticked files that could be
    /// rewritten count: one past the twentieth is unticked, and while twenty are ticked every
    /// other says so on its row. Unticking one frees its place; a file the limit unticked is
    /// ticked again when the task is another (audit 4, B13).
    pub fn recount_limit(&mut self) {
        let parts = self.task == TaskKind::Parts;
        if parts {
            self.parts
                .refresh_picker(&self.files, self.limits.rewrite_bytes);
            self.parts.source_lines = self
                .parts
                .source()
                .and_then(|i| self.files.get(i))
                .and_then(|f| f.text.as_deref())
                .map_or(0, |t| {
                    mdedit_core::split::line_count(&mdedit_core::split::Text::new(t))
                });
        }
        let limited_task =
            (parts && self.parts.source().is_some()) || self.task == TaskKind::Rewrite;
        let max = if parts {
            mdshared_app::parts::MAX_NOTES
        } else {
            self.limits.rewrite_files
        };
        let source = if parts { self.parts.source() } else { None };
        let mut n = 0;
        for (i, f) in self.files.iter_mut().enumerate() {
            f.limits = self.limits;
            f.over_limit = false;
            if !limited_task || Some(i) == source {
                if f.limited {
                    f.ticked = true;
                    f.limited = false;
                }
                continue;
            }
            if f.ticked
                && f.can_be_rewritten()
                && (!parts || f.size <= self.limits.rewrite_bytes as u64)
            {
                n += 1;
                if n > max {
                    f.ticked = false;
                    f.limited = true;
                }
            }
        }
        if limited_task && n >= max {
            for (i, f) in self.files.iter_mut().enumerate() {
                f.over_limit = Some(i) != source
                    && !f.ticked
                    && f.can_be_rewritten()
                    && (!parts || f.size <= self.limits.rewrite_bytes as u64);
            }
        }
    }

    /// The footer's summary: what goes, how much and in how many requests.
    pub fn summary(&self) -> String {
        if self.task == TaskKind::Parts {
            return self.parts_summary();
        }
        let n = self.count();
        if n == 0 {
            return "No file takes part.".to_string();
        }
        let s = if n == 1 { "" } else { "s" };
        match self.task {
            TaskKind::Notes => {
                let (pictures, texts) = self.notes_parts();
                let measures: Vec<&crate::notes_task::Measure> =
                    pictures.iter().map(|&i| &self.files[i].measure).collect();
                crate::notes_task::summary(&measures, texts.len(), self.notes.how_many, self.ai_on)
            }
            TaskKind::File => {
                if self.planned {
                    return format!("{n} file{s} placed");
                }
                if !self.asks_ai() {
                    return format!("{n} file{s} \u{00B7} no request");
                }
                let requests = n.div_ceil(self.limits.batch);
                let kb = self
                    .taking_part()
                    .iter()
                    .map(|&i| digest_of(&self.files[i]).len())
                    .sum::<usize>();
                format!(
                    "{n} file{s} \u{00B7} about {} KB in {requests} request{}",
                    kb.div_ceil(1000).max(1),
                    if requests == 1 { "" } else { "s" }
                )
            }
            TaskKind::Split => format!("{n} file{s} \u{00B7} a plan for each"),
            TaskKind::Rewrite => {
                let bytes: usize = self
                    .taking_part()
                    .iter()
                    .map(|&i| self.files[i].text.as_ref().map_or(0, |t| t.len()))
                    .sum();
                format!(
                    "{n} file{s} \u{00B7} {} KB in {n} request{}",
                    bytes.div_ceil(1000).max(1),
                    if n == 1 { "" } else { "s" }
                )
            }
            TaskKind::Parts => String::new(),
        }
    }

    /// The primary button's words.
    pub fn primary_label(&self) -> String {
        let n = self.count();
        let files = |n: usize| format!("{n} file{}", if n == 1 { "" } else { "s" });
        if self.planned {
            return if n == 0 {
                "Add to the library".to_string()
            } else {
                format!("Add {n} to the library")
            };
        }
        match self.task {
            TaskKind::Notes => {
                // A plan kept by Esc on its card (D-053): the button opens it again.
                if self
                    .notes_run
                    .as_ref()
                    .is_some_and(|r| r.arranged.is_some())
                {
                    return "Review the plan".to_string();
                }
                let (pictures, texts) = self.notes_parts();
                // After a stop, the pictures looked at already do not go again.
                let instruction = self.instruction.text();
                let to_send = match self
                    .notes_run
                    .as_ref()
                    .filter(|r| r.keeps(instruction.trim(), self.notes.text_out))
                {
                    Some(run) => pictures.iter().filter(|&&i| run.look(i).is_none()).count(),
                    None => pictures.len(),
                };
                crate::notes_task::primary_label(to_send, texts.len(), self.ai_on)
            }
            // The same words with the AI on or off: the footer says whether a request goes
            // (finding 16). With no file, no count: the button is off and the footer says why.
            TaskKind::File | TaskKind::Split if n == 0 => "Make the plan".to_string(),
            TaskKind::File | TaskKind::Split => format!("Make the plan for {}", files(n)),
            TaskKind::Rewrite if n == 0 => "Edit".to_string(),
            TaskKind::Rewrite => format!("Edit {}", files(n)),
            TaskKind::Parts if self.parts_ready_for_setup() => "Review the plan".into(),
            TaskKind::Parts if n == 0 && self.parts.source().is_some() => {
                "Make the plan for new notes".into()
            }
            TaskKind::Parts if n == 0 => "Make the plan".into(),
            TaskKind::Parts => format!("Make the plan for {}", parts_state::note_count(n)),
        }
    }

    /// Whether this task sends a request now (the AI is off for a File them, which needs none).
    pub fn asks_ai(&self) -> bool {
        match self.task {
            TaskKind::Rewrite | TaskKind::Parts => true,
            TaskKind::File | TaskKind::Notes => self.ai_on,
            TaskKind::Split => false,
        }
    }
}

/// A digest of one file as a "File them" request sends it: its name, size, date, first heading
/// and first bytes, at most two kilobytes.
pub fn digest_of(file: &FileEntry) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "{} \u{00B7} {}\n",
        file.name,
        size_text(file.size)
    ));
    if let Some(date) = &file.modified {
        out.push_str(&format!("modified: {date}\n"));
    }
    if let Some(h) = &file.heading {
        out.push_str(&format!("first heading: {h}\n"));
    }
    let sample: String = file.sample.chars().take(DIGEST_BYTES).collect();
    if !sample.is_empty() {
        out.push_str("first bytes:\n");
        out.push_str(&sample);
        out.push('\n');
    }
    // Cut at a character, never inside one: `truncate` inside a two- or three-byte letter
    // panics, and the release build aborts on a panic (audit 4, B1).
    let mut end = out.len().min(DIGEST_MAX);
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    out.truncate(end);
    out
}

/// The most bytes one file's digest takes in a "File them" request.
pub const DIGEST_MAX: usize = 2048;

/// The SHA-256 of a whole file's bytes, as a row's "the same as …" compares them (D-332):
/// two files whose digests are equal have the same bytes. It is made once, when the file is
/// added, on the thread its bytes were read on — never per frame. `sha2` is already in the lock
/// through `mdedit-ai`; no new package, and nothing is sent for it.
pub fn whole_digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    let made = sha2::Sha256::digest(bytes);
    let mut out = [0u8; 32];
    for (o, b) in out.iter_mut().zip(made.iter()) {
        *o = *b;
    }
    out
}

/// The date of `secs` since 1970, as `YYYY-MM-DD` (UTC), for a digest: the model need only a
/// rough date, and the program has no date library of its own.
pub fn date_of(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The year, month and day of a count of days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// "1.2 MB", "412 KB", "12 bytes".
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{bytes} bytes")
    }
}

/// The request text of "File them": the instruction and the batch, each file an id. The model
/// answers only the JSON of 5.6.
pub fn filing_prompt(instruction: &str, ids: &[usize], files: &[FileEntry]) -> String {
    let mut s = String::new();
    s.push_str("File these files into a notes library.\n");
    s.push_str("Answer with one JSON object and nothing else: {\"version\":1,\"files\":[{\"id\":0,\"title\":\"A title\",\"sections\":[\"Section\"]}]}. For a picture or another file placed with a text file, answer {\"id\":5,\"with\":0}. A file you cannot place is left out.\n");
    s.push_str(if instruction.trim().is_empty() {
        "No instruction was given: file each by what it is about.\n"
    } else {
        "INSTRUCTION: "
    });
    if !instruction.trim().is_empty() {
        s.push_str(instruction.trim());
        s.push('\n');
    }
    s.push_str("FILES:\n");
    for (at, &i) in ids.iter().enumerate() {
        let f = &files[i];
        match f.kind {
            FileKind::Text => s.push_str(&format!("{at}. {}", digest_of(f))),
            FileKind::Picture => {
                s.push_str(&format!("{at}. {} \u{00B7} a picture\n", f.name));
            }
            FileKind::Other => {
                s.push_str(&format!("{at}. {} \u{00B7} another kind of file\n", f.name));
            }
        }
    }
    s
}

/// The system text of "File them". The engine is told only a system text and a prompt; the JSON
/// contract lives here, in mdedit, never in the engine.
pub const FILING_SYSTEM: &str = "You file files into a Markdown notes library. You are given an instruction and a numbered list of files with a digest of each text file. Answer with one JSON object and nothing else: {\"version\":1,\"files\":[{\"id\":0,\"title\":\"A title\",\"sections\":[\"Section\"]}]}. A picture or another file placed with a text file answers with {\"id\":5,\"with\":0}; one you cannot place is left out. A title is at most 120 characters, one line; at most three sections, each one folder name. Never write a path.";

/// What a model's "File them" answer says about one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filed {
    pub id: usize,
    pub title: Option<String>,
    pub sections: Vec<String>,
    pub with: Option<usize>,
}

/// A read answer: the entries it placed, in the order of its ids, and the ids it named that
/// were not sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filing {
    pub placed: Vec<Filed>,
    pub unknown: usize,
}

/// Reads a "File them" answer. `ids` is the batch as sent: its place is the id the model saw and
/// its value is the file's place in the window. The first answer for an id wins; an id that was
/// not sent, and a `with` that names a file that is not a text file of the batch, are ignored.
pub fn read_filing(text: &str, ids: &[usize], files: &[FileEntry]) -> Result<Filing, String> {
    let json = answer::first_object(text).ok_or_else(|| "no JSON object".to_string())?;
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("not JSON: {e}"))?;
    let list = value
        .get("files")
        .and_then(|f| f.as_array())
        .ok_or_else(|| "the answer has no files".to_string())?;
    let mut placed: Vec<Filed> = Vec::new();
    let mut unknown = 0;
    for item in list {
        let Some(id) = item.get("id").and_then(|v| v.as_u64()).map(|v| v as usize) else {
            unknown += 1;
            continue;
        };
        if id >= ids.len() {
            unknown += 1;
            continue;
        }
        if placed.iter().any(|p| p.id == id) {
            continue;
        }
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .map(|t| clean_name(t, TITLE_MAX))
            .filter(|t| !t.is_empty());
        let sections: Vec<String> = item
            .get("sections")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let sections = clean_sections(&sections);
        let with = item
            .get("with")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        // `with` must name a text file of this batch: anything else is ignored (and the file is
        // left unplaced).
        let with = with.and_then(|w| {
            let at = ids.get(w)?;
            (files.get(*at)?.kind == FileKind::Text).then_some(w)
        });
        if title.is_none() && sections.is_empty() && with.is_none() {
            // An answer with nothing in it places nothing: the row is left "not placed".
            continue;
        }
        placed.push(Filed {
            id,
            title,
            sections,
            with,
        });
    }
    Ok(Filing { placed, unknown })
}

/// The files of a batch that the answer did not place.
#[cfg(test)]
pub fn unplaced(filing: &Filing, sent: usize) -> Vec<usize> {
    (0..sent)
        .filter(|id| !filing.placed.iter().any(|p| p.id == *id))
        .collect()
}

// ---- the list's rows --------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Focus {
    Instruction,
    Section,
    NewGroup,
    TakeFrom,
    SourceMode,
    /// The title of a row of File them's plan, typed after F2 ([`TaskScreen::title_edit`]).
    Title,
    /// No field: Esc has left the one the keyboard was in.
    None,
}

impl Focus {
    pub const TEXT: [Self; 4] = [
        Self::Instruction,
        Self::Section,
        Self::NewGroup,
        Self::Title,
    ];
}

impl Asking {
    pub fn chars_back(&self) -> Option<String> {
        (self.chars > 0).then(|| {
            format!(
                "{} {} back",
                mdedit_core::import::group_digits(self.chars),
                if self.chars == 1 {
                    "character"
                } else {
                    "characters"
                },
            )
        })
    }
}

/// A line of the list: a group's heading or a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRow {
    Heading(FileKind),
    PartsSource(usize),
    PartsSourceHeading,
    /// On the plan face: the files the model placed, with what each becomes.
    Placed,
    File(usize),
    /// The heading over the files a model could not place, on the plan face.
    Unplaced,
    /// The heading over the files no request took, on the plan face, each row saying why.
    NotSent,
    /// A picture's row on Write notes, with its thumbnail: taller than a file's.
    Picture(usize),
}

/// The rows to draw, in order. On the plan face the placed files come first, in the order they
/// were added, and the files the model could not place under "NOT PLACED", unticked. Before
/// that, text, pictures and other files each sit under their group's heading.
pub fn rows(s: &TaskScreen) -> Vec<ListRow> {
    let mut out: Vec<ListRow> = Vec::new();
    let source = if s.task == TaskKind::Parts {
        s.parts.source()
    } else {
        None
    };
    if let Some(i) = source {
        out.extend([ListRow::PartsSourceHeading, ListRow::PartsSource(i)]);
    }
    if s.planned {
        let placed: Vec<usize> = (0..s.files.len())
            .filter(|&i| {
                s.files[i].title.is_some()
                    || !s.files[i].sections.is_empty()
                    || s.files[i].with.is_some()
            })
            .collect();
        if !placed.is_empty() {
            out.push(ListRow::Placed);
            out.extend(placed.into_iter().map(ListRow::File));
        }
        let not: Vec<usize> = (0..s.files.len())
            .filter(|&i| {
                s.files[i].title.is_none()
                    && s.files[i].sections.is_empty()
                    && s.files[i].with.is_none()
            })
            .collect();
        // What went and was not placed, apart from what never went: a picture, a file the
        // library lists, one unticked (the hand-driven run, finding 12).
        let (sent, unsent): (Vec<usize>, Vec<usize>) =
            not.into_iter().partition(|&i| s.was_sent(i));
        if !sent.is_empty() {
            out.push(ListRow::Unplaced);
            out.extend(sent.into_iter().map(ListRow::File));
        }
        if !unsent.is_empty() {
            out.push(ListRow::NotSent);
            out.extend(unsent.into_iter().map(ListRow::File));
        }
        return out;
    }
    // Write notes puts its pictures first: they are what it is for.
    let order = if s.task == TaskKind::Notes {
        [FileKind::Picture, FileKind::Text, FileKind::Other]
    } else {
        [FileKind::Text, FileKind::Picture, FileKind::Other]
    };
    for kind in order {
        let of: Vec<usize> = (0..s.files.len())
            .filter(|&i| Some(i) != source && s.files[i].kind == kind)
            .collect();
        // File its parts with only its source still says, under the text heading, that every
        // part goes to a new note (review of #51, 18).
        let source_alone = kind == FileKind::Text && source.is_some() && s.ai_on;
        if of.is_empty() && !source_alone {
            continue;
        }
        out.push(ListRow::Heading(kind));
        if kind == FileKind::Picture && s.task == TaskKind::Notes {
            out.extend(of.into_iter().map(ListRow::Picture));
        } else {
            out.extend(of.into_iter().map(ListRow::File));
        }
    }
    out
}

/// The height of the list's content in `s` as last made.
pub fn content_h(rows: &[ListRow]) -> f32 {
    rows.iter()
        .map(|r| match r {
            ListRow::Heading(_)
            | ListRow::Placed
            | ListRow::Unplaced
            | ListRow::NotSent
            | ListRow::PartsSourceHeading => GROUP_H,
            ListRow::File(_) | ListRow::PartsSource(_) => ROW_H,
            ListRow::Picture(_) => PICTURE_ROW_H,
        })
        .sum::<f32>()
        + 8.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const REWRITE_MAX_FILES: usize = mdedit_core::prefs::AI_REWRITE_FILES_DEFAULT;

    fn entry(name: &str, kind: FileKind) -> FileEntry {
        let path = PathBuf::from(name);
        FileEntry {
            path: path.clone(),
            name: name.to_string(),
            size: 10,
            kind,
            why: None,
            ticked: true,
            text: Some("text\n".to_string()),
            bom: false,
            sample: "text\n".to_string(),
            digest: None,
            heading: None,
            title: None,
            title_names: false,
            sections: Vec::new(),
            with: None,
            over_limit: false,
            limited: false,
            eol: "\n".to_string(),
            modified: None,
            already: false,
            done: false,
            limits: Limits::default(),
            measure: Default::default(),
            thumb: None,
        }
    }

    /// Audit 4, B13: the twenty a rewrite takes are the ticked ones. Unticking one of them frees
    /// a place for another; a file the limit unticked is ticked again under another task.
    #[test]
    fn the_twenty_a_rewrite_takes_are_counted_among_the_ticked_files() {
        let mut s = TaskScreen::new(
            TaskKind::File,
            Vec::new(),
            DestChoice::New(String::new()),
            Vec::new(),
            "Claude".to_string(),
        );
        for i in 0..25 {
            s.files.push(entry(&format!("n{i}.md"), FileKind::Text));
        }
        s.files[24].already = true;
        s.files[24].ticked = false;
        s.set_task(TaskKind::Rewrite);
        let ticked = |s: &TaskScreen| s.files.iter().filter(|f| f.ticked).count();
        assert_eq!(ticked(&s), REWRITE_MAX_FILES);
        assert!(s.files[19].ticked && !s.files[20].ticked);
        let limit = format!("only {REWRITE_MAX_FILES} files a run");
        assert_eq!(
            s.files[20].reason_for(TaskKind::Rewrite),
            Some(limit.clone())
        );
        assert_eq!(
            s.files[24].reason_for(TaskKind::File).as_deref(),
            Some("already in the library"),
            "File them leaves out a file the library lists"
        );
        assert!(
            !s.files[24].ticked,
            "an unticked file is not ticked by the change of task"
        );
        // Unticking the first frees its place: the twenty-first can be ticked.
        s.toggle(0);
        assert!(!s.files[0].ticked);
        assert_eq!(s.files[20].reason_for(TaskKind::Rewrite), None);
        s.toggle(20);
        assert!(s.files[20].ticked, "the freed place is taken");
        assert_eq!(ticked(&s), REWRITE_MAX_FILES);
        assert_eq!(
            s.files[21].reason_for(TaskKind::Rewrite),
            Some(limit.clone())
        );
        assert_eq!(
            s.files[0].reason_for(TaskKind::Rewrite),
            Some(limit),
            "with twenty ticked, the one unticked waits too"
        );
        s.toggle(21);
        assert!(!s.files[21].ticked, "no twenty-first");
        // File them takes them all: the ones the limit unticked are ticked again, the one the
        // owner unticked is not.
        s.set_task(TaskKind::File);
        assert!(s.files[21].ticked && s.files[23].ticked);
        assert!(!s.files[0].ticked);
    }

    #[test]
    fn a_picture_is_a_picture_and_a_pdf_says_why_it_is_not_text() {
        let mut f = entry("lasagne.jpg", FileKind::Picture);
        f.text = None;
        assert_eq!(
            f.reason_for(TaskKind::Rewrite).as_deref(),
            Some("a picture: not sent for this task")
        );
        assert_eq!(
            f.reason_for(TaskKind::File).as_deref(),
            Some(PICTURE_NOT_FILED),
            "File them never files a picture (D-204)"
        );
        f.ticked = true;
        assert!(!f.takes_part(TaskKind::File));
        let mut pdf = entry("menu.pdf", FileKind::Other);
        pdf.why = other_reason("pdf").map(str::to_string);
        assert_eq!(
            pdf.reason_for(TaskKind::Rewrite).as_deref(),
            Some("PDF: this task needs text")
        );
    }

    #[test]
    fn a_rewrite_refuses_a_file_over_200_kb_with_the_numbers() {
        let mut f = entry("long.md", FileKind::Text);
        f.size = 412_000;
        f.text = None;
        assert_eq!(
            f.reason_for(TaskKind::Rewrite).as_deref(),
            Some("too long for one request: 412 KB of 200 KB")
        );
        assert!(f.reason_for(TaskKind::Split).is_none());
    }

    #[test]
    fn a_filing_answer_places_what_was_sent_and_ignores_an_id_it_was_not() {
        let files = vec![
            entry("a.md", FileKind::Text),
            entry("b.md", FileKind::Text),
            entry("c.jpg", FileKind::Picture),
        ];
        let ids = [0, 1, 2];
        let answer = r#"{"version":1,"files":[
            {"id":0,"title":"Pasta","sections":["Food","Dinner"]},
            {"id":2,"with":0},
            {"id":9,"title":"Not sent"},
            {"id":0,"title":"The first one wins"}
        ]}"#;
        let filing = read_filing(answer, &ids, &files).expect("it reads");
        assert_eq!(filing.unknown, 1);
        assert_eq!(filing.placed.len(), 2);
        assert_eq!(filing.placed[0].title.as_deref(), Some("Pasta"));
        assert_eq!(filing.placed[0].sections, ["Food", "Dinner"]);
        assert_eq!(filing.placed[1].with, Some(0));
        assert_eq!(unplaced(&filing, ids.len()), vec![1]);
    }

    #[test]
    fn a_with_that_names_a_picture_is_ignored() {
        let files = vec![
            entry("a.md", FileKind::Text),
            entry("b.jpg", FileKind::Picture),
        ];
        let filing = read_filing(
            r#"{"version":1,"files":[{"id":1,"with":1}]}"#,
            &[0, 1],
            &files,
        )
        .expect("it reads");
        assert!(filing.placed.is_empty());
    }

    #[test]
    fn a_date_is_the_utc_day_since_1970() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(86_400 * 11_017), "2000-03-01");
        assert_eq!(date_of(1_763_856_000), "2025-11-23");
    }

    #[test]
    fn a_title_is_one_clean_line_and_a_section_a_folder_name() {
        assert_eq!(clean_name("  Pasta\nsecond line", TITLE_MAX), "Pasta");
        assert_eq!(clean_name("a\u{0007}b", TITLE_MAX), "ab");
        assert_eq!(
            clean_sections(&[
                "Food/Drink".to_string(),
                "  ".to_string(),
                "A:B".to_string(),
                "Fourth".to_string()
            ]),
            ["Food_Drink", "A_B", "Fourth"]
        );
    }

    #[test]
    fn the_digest_is_at_most_two_kilobytes_and_holds_the_heading() {
        let mut f = entry("a.md", FileKind::Text);
        f.sample = "x".repeat(5000);
        f.heading = Some("Pasta".to_string());
        let d = digest_of(&f);
        assert!(d.len() <= 2048, "{}", d.len());
        assert!(d.contains("first heading: Pasta"));
        assert_eq!(
            first_heading("# Pasta\n\n# Second\n"),
            Some("Pasta".to_string())
        );
    }

    /// Audit 4, B1: a digest whose 2,048th byte falls inside a letter is cut before it, and
    /// does not panic (the release build aborts on a panic). Every offset of the cut is tried,
    /// with letters of two, three and four bytes.
    #[test]
    fn the_digest_is_cut_at_a_character_whatever_the_letters() {
        for letter in ["ж", "語", "😀"] {
            for lead in 0..4 {
                let mut f = entry(&format!("{}.md", "a".repeat(lead)), FileKind::Text);
                f.heading = Some("T".to_string());
                f.sample = letter.repeat(1300);
                let d = digest_of(&f);
                assert!(d.len() <= DIGEST_MAX, "{}", d.len());
                assert!(d.len() > DIGEST_MAX - 4, "{}", d.len());
                assert!(d.ends_with(letter), "{letter} {lead}");
            }
        }
    }

    #[test]
    fn the_list_puts_text_first_and_then_the_pictures() {
        let mut s = TaskScreen::new(
            TaskKind::File,
            Vec::new(),
            DestChoice::Decide,
            Vec::new(),
            String::new(),
        );
        s.files = vec![
            entry("x.jpg", FileKind::Picture),
            entry("a.md", FileKind::Text),
        ];
        assert_eq!(
            rows(&s),
            vec![
                ListRow::Heading(FileKind::Text),
                ListRow::File(1),
                ListRow::Heading(FileKind::Picture),
                ListRow::File(0)
            ]
        );
    }

    /// Fable's review of C2, nit: each file copied and not moved is given its own reason; one
    /// reason for all is said once.
    #[test]
    fn the_message_gives_each_file_its_own_reason() {
        use mdedit_core::moves::copy_in::{self as ci, Copy, MoveOut, MovePlan, Planned};
        let planned = |name: &str| Planned {
            from: PathBuf::from(format!("/desk/{name}")),
            copy: Copy::New {
                to: PathBuf::from(format!("/lib/{name}")),
                text: None,
            },
            pictures: Vec::new(),
            rewrites: 0,
            note: None,
        };
        let plan = vec![planned("a.md"), planned("b.md")];
        let mp = MovePlan {
            stays: vec![
                (PathBuf::from("/desk/a.md"), ci::OTHER_DRIVE.to_string()),
                (PathBuf::from("/desk/b.md"), ci::UNSAVED.to_string()),
            ],
            ..MovePlan::default()
        };
        let text = moved_text(&plan, &mp, &MoveOut::default());
        assert_eq!(
            text,
            format!(
                "2 copied, not moved: a.md ({}); b.md ({})",
                ci::OTHER_DRIVE,
                ci::UNSAVED
            )
        );
        let same = MovePlan {
            stays: vec![
                (PathBuf::from("/desk/a.md"), ci::UNSAVED.to_string()),
                (PathBuf::from("/desk/b.md"), ci::UNSAVED.to_string()),
            ],
            ..MovePlan::default()
        };
        assert_eq!(
            moved_text(&plan, &same, &MoveOut::default()),
            format!("2 copied, not moved ({})", ci::UNSAVED)
        );
    }

    /// The cost of the whole-file digest a row's "the same as …" rests on: SHA-256 over 50 MB of
    /// bytes, at the worst the window can see — a file the window reads is at most
    /// [`ADD_MAX`] (8 MB), a fifth of this, and one over that is never read at all. Run with
    /// `cargo +1.99.1 test --release -p mdedit cost_of_a_whole_file_digest -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn cost_of_a_whole_file_digest() {
        let bytes = vec![0x5au8; 50 << 20];
        let start = std::time::Instant::now();
        let made = whole_digest(&bytes);
        let took = start.elapsed();
        println!(
            "SHA-256 of 50 MB: {took:.1?} ({:.0} MB/s)",
            50.0 / took.as_secs_f64()
        );
        assert_eq!(made.len(), 32);
    }
}
