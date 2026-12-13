//! File its parts: the source choice and the exact disk snapshots handed to the shared contract.
//! No writes. The UI retains the checked plan and the numbered input behind it for the review.

use super::{FileEntry, FileKind, TaskScreen};
use mdedit_core::{buffer::Buffer, split::Heading};
use mdshared_app::parts;
use mdshared_ui::dropdown::Dropdown;
use std::path::PathBuf;

pub const CHOOSE_SOURCE: &str = "Choose the note to take from first.";
/// The list's heading over the notes to file into when none is ticked: the run still goes, and
/// the AI names new notes for every part (`docs/ai-tasks-next-plan.md` 3.5).
pub const NOTHING_TICKED: &str = "NOTHING TICKED TO FILE INTO · EVERY PART GOES TO A NEW NOTE";
/// The most names of the source's folder a plan compares new notes with. A folder of more is
/// compared with these; the write's `create_new` still refuses any name that is taken.
const FOLDER_NAMES: usize = 100_000;

pub struct PartsState {
    pub picker: Dropdown<Option<usize>>,
    pub take: bool,
    pub pending: Option<Box<Pending>>,
    pub ready: Option<Box<Ready>>,
    pub source_lines: usize,
    /// Where a one-file window was opened, until File its parts is first picked.
    pub origin: Option<(PathBuf, Option<PathBuf>)>,
    pub peers: Option<PeerOffer>,
    pub key_focus: bool,
    pub stacked: bool,
    /// The source the window was opened on from a row of the library, and that row's library
    /// file: new notes from that source are listed there (review of #51, 14).
    pub group: Option<(PathBuf, PathBuf)>,
}

pub struct PeerOffer {
    pub group: String,
    pub paths: Vec<PathBuf>,
}

impl Default for PartsState {
    fn default() -> Self {
        Self {
            picker: Dropdown::new([(None, "Choose a note…")], 0),
            take: true,
            pending: None,
            ready: None,
            source_lines: 0,
            origin: None,
            peers: None,
            key_focus: false,
            stacked: false,
            group: None,
        }
    }
}

impl PartsState {
    pub fn source(&self) -> Option<usize> {
        self.picker.selected_value().copied().flatten()
    }

    pub fn select_source(&mut self, file: usize) {
        if let Some(i) = self
            .picker
            .options()
            .iter()
            .position(|(v, _)| *v == Some(file))
        {
            self.picker.select(i);
        }
    }

    pub fn refresh_picker(&mut self, files: &[FileEntry], limit: usize) {
        let eligible = files.iter().enumerate().filter(|(_, file)| {
            !file.done
                && file.kind == FileKind::Text
                && file.text.is_some()
                && file.size <= limit as u64
        });
        let options = eligible.map(|(i, f)| (Some(i), f.name.as_str()));
        let options = std::iter::once((None, "Choose a note…")).chain(options);
        if self
            .picker
            .options()
            .iter()
            .map(|(i, s)| (*i, s.as_str()))
            .eq(options.clone())
        {
            return;
        }
        let old = self.source();
        self.picker = Dropdown::new(options, 0);
        if let Some(i) = old {
            self.select_source(i);
        }
    }
}

pub struct Pending {
    pub input: PartsInput,
    pub request: parts::Request,
    pub retried: bool,
    pub sent: mdshared_app::runs::Sent,
    pub submission: Option<PartsSubmission>,
}

#[derive(Clone)]
pub(crate) struct PartsSubmission {
    pub window: u64,
    pub selection: PartsRead,
    pub connection: (serde_json::Value, String, String),
}

/// A parked card's setup key and summary. Its plan and snapshots live only in the card.
pub struct Ready {
    pub source: PathBuf,
    pub notes: Vec<PathBuf>,
    pub instruction: String,
    pub summary: String,
}

impl Ready {
    pub fn new(plan: &parts::Plan, input: &PartsInput) -> Self {
        let kept = plan.parts().len();
        let ticked = plan.parts().iter().filter(|p| p.ticked).count();
        let dropped = plan.counts().asked.saturating_sub(kept);
        let parts = crate::import_ui::count(kept, "part", "parts");
        let headings =
            crate::import_ui::count(plan.headings().count(), "new heading", "new headings");
        let new_notes = plan.new_notes().count();
        let headings = if new_notes == 0 {
            headings
        } else {
            format!(
                "{headings} · {}",
                crate::import_ui::count(new_notes, "new note", "new notes")
            )
        };
        let summary = if plan
            .parts()
            .iter()
            .all(|p| p.note.is_none() && p.new_note().is_none())
        {
            format!(
                "Nothing to file: the AI placed no line of {}.",
                input.source.name
            )
        } else if dropped == 0 {
            format!("{parts} · {ticked} ticked · {headings}")
        } else {
            format!("{parts} · {ticked} ticked · {headings} · {dropped} left out")
        };
        Self {
            source: input.source.path.clone(),
            notes: input.notes.iter().map(|n| n.path.clone()).collect(),
            instruction: input.instruction.clone(),
            summary,
        }
    }
}

/// The paths and exact bytes in request order (the model sees only names, never paths).
pub struct PartsInput {
    pub source: Snapshot,
    pub notes: Vec<Snapshot>,
    pub take: bool,
    pub instruction: String,
}

pub struct Snapshot {
    pub path: PathBuf,
    pub name: String,
    pub text: String,
    headings: Vec<Heading>,
}

impl Snapshot {
    pub fn new(path: PathBuf, name: String, text: String) -> Self {
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let headings = crate::plan_ui::headings_of(&Buffer::from_text(body));
        Self {
            path,
            name,
            text,
            headings,
        }
    }

    fn read(path: &std::path::Path, name: &str, limit: usize) -> Result<Self, String> {
        let fail = |why: &str| format!("{name}: {why}. Nothing was sent.");
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| fail(&format!("could not be read: {e}")))?;
        if !meta.is_file() {
            return Err(fail("not a file"));
        }
        let bytes = crate::library_pane::read_regular_stable(path, limit).map_err(|e| {
            if e.kind() == std::io::ErrorKind::FileTooLarge {
                fail(&format!(
                    "too long for one request: {} KB of {} KB",
                    meta.len().div_ceil(1000),
                    limit / 1000
                ))
            } else {
                fail(&e.to_string())
            }
        })?;
        let text =
            String::from_utf8(bytes).map_err(|_| fail("not UTF-8: save it as UTF-8 first"))?;
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        if body.is_empty() || body.contains('\0') {
            return Err(fail(if body.is_empty() {
                "empty"
            } else {
                "not a text file"
            }));
        }
        Ok(Self::new(path.to_owned(), name.to_owned(), text))
    }

    fn note(&self) -> parts::Note<'_> {
        parts::Note {
            name: &self.name,
            text: &self.text,
            headings: &self.headings,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PartsRead {
    source: (PathBuf, String),
    notes: Vec<(PathBuf, String)>,
    limit: usize,
    take: bool,
    instruction: String,
}

impl PartsRead {
    pub(crate) fn capture(s: &TaskScreen) -> Result<Self, String> {
        let source = s
            .parts
            .source()
            .and_then(|i| s.files.get(i))
            .ok_or(CHOOSE_SOURCE)?;
        let notes = s
            .taking_part()
            .into_iter()
            .take(parts::MAX_NOTES)
            .filter_map(|i| s.files.get(i).map(|f| (f.path.clone(), f.name.clone())))
            .collect();
        Ok(Self {
            source: (source.path.clone(), source.name.clone()),
            notes,
            limit: s.limits.rewrite_bytes,
            take: s.parts.take,
            instruction: s.instruction.text().trim().into(),
        })
    }

    pub(crate) fn still_selected(&self, screen: &TaskScreen) -> bool {
        Self::capture(screen).is_ok_and(|current| current == *self)
    }

    pub(crate) fn read(self) -> Result<PartsInput, String> {
        self.read_cancellable(&std::sync::atomic::AtomicBool::new(false))
    }

    pub(crate) fn read_cancellable(
        self,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<PartsInput, String> {
        let check = || crate::app::disk_scan::cancelled(stop).map_err(|e| e.to_string());
        check()?;
        let source = Snapshot::read(&self.source.0, &self.source.1, self.limit)?;
        let notes: Vec<_> = self
            .notes
            .iter()
            .map(|(path, name)| {
                check()?;
                Snapshot::read(path, name, self.limit)
            })
            .collect::<Result<_, _>>()?;
        check()?;
        // A second spelling of the source must never be numbered as a destination.
        let source_path = mdshared_app::paths::canonical_or_absolute(&source.path);
        for note in &notes {
            check()?;
            if mdshared_app::paths::same_path(
                &source_path,
                &mdshared_app::paths::canonical_or_absolute(&note.path),
            ) {
                return Err("The same file is both the source and a destination. Untick the destination. Nothing was sent.".into());
            }
        }
        Ok(PartsInput {
            source,
            notes,
            take: self.take,
            instruction: self.instruction,
        })
    }
}

impl PartsInput {
    pub fn read(s: &TaskScreen) -> Result<Self, String> {
        PartsRead::capture(s)?.read()
    }

    pub fn request(&self, instruction: &str) -> Result<parts::Request, String> {
        let notes: Vec<_> = self.notes.iter().map(Snapshot::note).collect();
        parts::request(instruction, self.source.note(), &notes).map_err(|e| format!(
            "Too much for one request: {} and the headings of {} are {} KB of {} KB. Untick some notes, or split the source first.",
            self.source.name, note_count(notes.len()), e.needed.div_ceil(1000), e.limit / 1000,
        ))
    }

    /// The answer read with new notes, against the names in the source's folder as they are
    /// now: the plan is made once, and the folder is listed once for it.
    pub fn parse(&self, answer: &str) -> Result<parts::Plan, parts::Fault> {
        self.parse_cancellable(answer, &std::sync::atomic::AtomicBool::new(false))
    }

    pub(crate) fn parse_cancellable(
        &self,
        answer: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<parts::Plan, parts::Fault> {
        self.parse_in(
            answer,
            &folder_names_while(&self.source.path, || {
                !stop.load(std::sync::atomic::Ordering::Acquire)
            }),
        )
    }

    /// [`PartsInput::parse`] against the names given, for a demo whose files are not on disk.
    pub fn parse_in(&self, answer: &str, folder: &[String]) -> Result<parts::Plan, parts::Fault> {
        let notes: Vec<_> = self.notes.iter().map(Snapshot::note).collect();
        parts::parse_new_exact(answer.as_bytes(), self.source.note(), &notes, folder)
    }
}

/// The names of the files and folders beside `source`, names only, at most [`FOLDER_NAMES`].
/// A folder that cannot be listed gives none: the write refuses a taken name all the same.
fn folder_names_while(source: &std::path::Path, mut keep: impl FnMut() -> bool) -> Vec<String> {
    let Some(dir) = source.parent().filter(|d| !d.as_os_str().is_empty()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .take_while(|_| keep())
        .filter_map(Result::ok)
        .take(FOLDER_NAMES)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

pub fn note_count(n: usize) -> String {
    crate::import_ui::count(n, "note", "notes")
}

impl TaskScreen {
    pub fn parts_blocked(&self) -> Option<String> {
        if self.parts_ready_for_setup() {
            return None;
        }
        self.parts.source().is_none().then(|| CHOOSE_SOURCE.into())
    }

    pub fn parts_ready_for_setup(&self) -> bool {
        self.parts.ready.as_ref().is_some_and(|r| {
            r.instruction == self.instruction.text().trim()
                && self
                    .parts
                    .source()
                    .and_then(|i| self.files.get(i))
                    .is_some_and(|f| f.path == r.source)
                && self
                    .taking_part()
                    .iter()
                    .take(parts::MAX_NOTES)
                    .map(|&i| &self.files[i].path)
                    .eq(&r.notes)
        })
    }

    pub fn parts_summary(&self) -> String {
        if let Some(r) = self
            .parts
            .ready
            .as_ref()
            .filter(|_| self.asking.is_none() && self.parts_ready_for_setup())
        {
            return r.summary.clone();
        }
        let Some(f) = self.parts.source().and_then(|i| self.files.get(i)) else {
            return "One source, filed into the notes you tick.".into();
        };
        let ids = self.taking_part();
        let notes = if ids.is_empty() {
            "new notes".to_string()
        } else {
            note_count(ids.len())
        };
        let bytes = self.asking.as_ref().map_or_else(
            || {
                f.size as usize
                    + ids
                        .iter()
                        .map(|&i| self.files[i].sample.len())
                        .sum::<usize>()
            },
            |a| a.prompt.len(),
        );
        format!(
            "{} into {notes} · about {} KB in 1 request",
            f.name,
            bytes.div_ceil(1000).max(1)
        )
    }
}
