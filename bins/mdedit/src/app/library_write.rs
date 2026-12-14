//! What the notes library pane's menus do: each is one write to a library file, made through the
//! writers of [`mdshared_app::library`] and never by editing text here. A write is refused while
//! the file is open in a tab with changes not saved, is made only when the new text reads back as
//! the old notes plus the change, and goes through `files::replace`, the write for the owner's
//! own files. A file that begins with a byte order mark keeps it, and one that is not UTF-8 text
//! is refused rather than written back changed. A writer that finds nothing to do (it gives
//! `None`) leaves the file alone without a word. The notes themselves are never written, moved or
//! deleted.

use super::disk_scan::{self, Revisions, Scan};
use super::*;
use crate::commands::strings;
use crate::library_pane::{DeleteApproval, Edit, EditKind, Kind, Moving, Removal, Row};
use crate::ui::{BarField, DialogKind, LibAct, Popup, PopupKind};
use mdshared_app::library::{self, Parsed};
use mdshared_app::paths::{canonical_or_absolute, same_path};
use std::sync::atomic::AtomicBool;

fn delete_revision(path: &Path) -> std::io::Result<DeleteApproval> {
    let (file, meta) = crate::library_pane::open_regular(path)?;
    delete_revision_from(path, file, meta)
}

fn delete_revision_from(
    path: &Path,
    file: std::fs::File,
    meta: std::fs::Metadata,
) -> std::io::Result<DeleteApproval> {
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(std::io::Error::other(
            "the library file is not an ordinary file",
        ));
    }
    let identity = crate::docs::file_identity(&file)?;
    let bytes = crate::library_pane::read_open_regular(&file, &meta, library::MAX_FILE_BYTES)?;
    let after = file.metadata()?;
    if after.len() != meta.len() || after.modified()? != meta.modified()? {
        return Err(std::io::Error::other("the file changed while it was read"));
    }
    Ok(DeleteApproval {
        file: path.into(),
        identity,
        bytes,
        _original: file,
    })
}

pub(super) fn deletion_recovery_notice(group: &str, path: &Path) -> String {
    format!(
        "{} Recoverable at {} (kept until you remove it).",
        strings::library_deleted(group),
        path.display()
    )
}

enum Deleted {
    Changed,
    #[cfg(windows)]
    Removed,
    #[cfg(not(windows))]
    Kept(PathBuf),
}

#[cfg(windows)]
fn delete_confirmed(
    approval: DeleteApproval,
    check: impl Fn() -> bool,
) -> std::io::Result<Deleted> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::GENERIC_READ,
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FileDispositionInfo, SetFileInformationByHandle,
        },
    };
    let file = std::fs::File::options()
        .read(true)
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&approval.file)?;
    let meta = file.metadata()?;
    let current = delete_revision_from(&approval.file, file, meta)?;
    if current.identity != approval.identity || current.bytes != approval.bytes {
        return Ok(Deleted::Changed);
    }
    if !check() {
        return Err(std::io::Error::other(DELETE_LISTING_CHANGED));
    }
    drop(approval);
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the verified open handle and disposition buffer live through the call.
    let set = unsafe {
        SetFileInformationByHandle(
            current._original.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if set == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(Deleted::Removed)
    }
}

#[cfg(not(windows))]
fn delete_confirmed(
    approval: DeleteApproval,
    check: impl Fn() -> bool,
) -> std::io::Result<Deleted> {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let current = delete_revision(&approval.file)?;
    if current.identity != approval.identity || current.bytes != approval.bytes {
        return Ok(Deleted::Changed);
    }
    let parent = approval
        .file
        .parent()
        .ok_or_else(|| std::io::Error::other("no parent directory"))?;
    let (recovery, saved) = loop {
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let recovery = parent.join(format!(".mdedit-deleted-{}-{nonce}", std::process::id()));
        match std::fs::DirBuilder::new().mode(0o700).create(&recovery) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        let saved = recovery.join(approval.file.file_name().unwrap_or_default());
        #[cfg(test)]
        DELETE_BEFORE_RENAME.with(|hook| {
            if let Some(hook) = hook.take() {
                hook(&approval.file, &saved);
            }
        });
        if !check() {
            let _ = std::fs::remove_dir(&recovery);
            return Err(std::io::Error::other(DELETE_LISTING_CHANGED));
        }
        match crate::docs::move_no_replace(&approval.file, &saved) {
            Ok(()) => break (recovery, saved),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                let _ = std::fs::remove_dir(&recovery);
                return Err(e);
            }
        }
    };
    if std::fs::symlink_metadata(&saved).is_ok_and(|meta| meta.is_file())
        && delete_revision(&saved)
            .is_ok_and(|now| now.identity == approval.identity && now.bytes == approval.bytes)
    {
        return Ok(Deleted::Kept(saved));
    }
    // A racer was moved aside. Never replace something that appeared at the original path.
    match crate::docs::move_no_replace(&saved, &approval.file) {
        Ok(()) => {
            let _ = std::fs::remove_dir(&recovery);
            Ok(Deleted::Changed)
        }
        Err(e) => Err(std::io::Error::other(format!(
            "the library file changed and could not be put back ({e}). It was kept at {}",
            saved.display()
        ))),
    }
}

#[cfg(all(unix, test))]
type DeleteBeforeRename = fn(&Path, &Path);

#[cfg(all(unix, test))]
thread_local! {
    static DELETE_BEFORE_RENAME: std::cell::Cell<Option<DeleteBeforeRename>> = const { std::cell::Cell::new(None) };
}

pub(super) const DELETE_LISTING_CHANGED: &str =
    "The library changed during the check. Open the delete question again.";

type DeleteSnapshot = (DeleteApproval, String, usize, Revisions);

pub(super) struct DeleteWork {
    origin: super::disk_scan::WindowOrigin,
    dir: PathBuf,
    approved: Option<DeleteApproval>,
    result: Result<DeleteSnapshot, String>,
}

type DeleteCommit = Result<(String, Option<crate::library_pane::LibraryRead>), String>;

pub(super) enum DeleteResult {
    Checked(Box<DeleteWork>),
    Committed(Box<DeleteCommit>, u64, Box<super::disk_scan::WindowOrigin>),
}

fn delete_snapshot(dir: &Path, file: &Path, stop: &AtomicBool) -> Result<DeleteSnapshot, String> {
    let real = file.canonicalize().ok();
    let root = dir.canonicalize().ok();
    if !real.as_ref().is_some_and(|real| {
        real.is_file()
            && real
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            && root.as_deref() == real.parent()
    }) {
        return Err(strings::LIBRARY_NOT_IN_FOLDER.into());
    }
    let mut revisions = Revisions::default();
    let mut budget = usize::MAX;
    let read = crate::library_pane::checked_groups_with(dir, stop, &mut revisions, &mut budget)
        .map_err(|e| {
            format!("The library could not be checked in full: {e}. The file was kept.")
        })?;
    let approval = delete_revision(file).map_err(|e| strings::library_failed(&e.to_string()))?;
    for (group, entry) in read.entries() {
        disk_scan::cancelled(stop).map_err(|e| e.to_string())?;
        let identity = revisions.watch_target(&entry.path).map_err(|e| {
            format!(
                "Could not check {}: {e}. The file was kept.",
                entry.path.display()
            )
        })?;
        if entry.path == file || identity == Some(approval.identity) {
            return Err(strings::library_is_a_note(
                &file.file_name().unwrap_or_default().to_string_lossy(),
                &group.name,
                &entry.sections,
            ));
        }
    }
    let parsed = library::parse(&mdshared_app::files::decode(&approval.bytes).0, dir);
    let name = parsed.name.unwrap_or_else(|| {
        file.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    Ok((approval, name, parsed.entries.len(), revisions))
}

fn delete_commit(
    approval: DeleteApproval,
    group: &str,
    revisions: &Revisions,
) -> Result<String, String> {
    let dir = approval.file.parent().ok_or(strings::LIBRARY_NO_FOLDER)?;
    let _lock =
        coordinated(|| library::LibraryLock::try_acquire(dir)).map_err(library_io_notice)?;
    match delete_confirmed(approval, || revisions.listings_current()) {
        #[cfg(windows)]
        Ok(Deleted::Removed) => Ok(strings::library_deleted(group)),
        #[cfg(not(windows))]
        Ok(Deleted::Kept(saved)) => Ok(deletion_recovery_notice(group, &saved)),
        Ok(Deleted::Changed) => {
            Err("The library file changed. Open the delete question again.".into())
        }
        Err(e) => Err(strings::library_failed(&e.to_string())),
    }
}

/// Whether two folders are one folder on disk: each asked of the disk where it exists, by
/// `comparable`, which also folds a `.` or `..` that follows a folder that is not there, on every
/// system, so `home: Trip/..` is the folder it names (audit 4, F14; D-165, the fold now in the
/// shared crate). `same_path` alone compares the spelling.
pub(super) fn same_folder(a: &Path, b: &Path) -> bool {
    use mdshared_app::paths::comparable;
    same_path(&comparable(a), &comparable(b))
}

/// A library file's text, as its writers take it: decoded, with a UTF-8 byte order mark set
/// aside (`true`) to be written back. A file that is not UTF-8 text (another code page, or
/// UTF-16) is refused, as `put_note` refuses it: written back it would change every letter
/// outside ASCII. The pane reads such a file and lists it; only the writers refuse it (audit 3
/// C9, audit 4 F17). The reason is said plainly, for the caller to put in its sentence.
pub(super) fn library_text(file: &Path) -> Result<(String, bool), String> {
    use mdshared_app::files;
    let bytes = crate::library_pane::read_regular_bounded(file, library::MAX_FILE_BYTES).map_err(
        |error| match error.kind() {
            std::io::ErrorKind::NotFound => library::ReadTextError::NotFound.to_string(),
            std::io::ErrorKind::FileTooLarge => library::ReadTextError::TooLarge.to_string(),
            _ => error.to_string(),
        },
    )?;
    let (text, invalid) = files::decode(&bytes);
    if invalid || files::utf16_marked(&bytes) || text.contains('\0') {
        return Err(library::put::PutError::NotUtf8.to_string());
    }
    Ok((text.into_owned(), bytes.starts_with(&[0xEF, 0xBB, 0xBF])))
}

/// Writes a library file's new `text`, with the byte order mark it had (`bom`), through
/// `files::replace`: a temporary name of its own beside the file, the file's permissions kept, a
/// read-only file refused, and nothing left behind when it fails (audit 4, RB3).
pub(super) fn library_put_text(file: &Path, text: &str, bom: bool) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    bytes.extend_from_slice(text.as_bytes());
    mdshared_app::files::replace_coordinated(file, &bytes)
}

pub(super) fn library_io_notice(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::WouldBlock {
        strings::LIBRARY_WRITE_BUSY.into()
    } else {
        strings::library_failed(&e.to_string())
    }
}

/// Call on an existing disk writer. Preserve the submitted work while a sibling finishes.
pub(super) fn retry_busy<T>(mut work: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..8 {
        match work() {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            result => return result,
        }
    }
    work()
}

thread_local! {
    static DISK_WRITER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn on_disk_writer<T>(work: impl FnOnce() -> T) -> T {
    let previous = DISK_WRITER.replace(true);
    let result = work();
    DISK_WRITER.set(previous);
    result
}

/// Disk commits can wait briefly and keep their inputs intact. A window-thread
/// caller takes only the nonblocking first attempt.
pub(super) fn coordinated<T>(mut work: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    if DISK_WRITER.get() {
        retry_busy(work)
    } else {
        work()
    }
}

/// Why a write was refused when the file changed between its read and its write.
pub(super) const LIBRARY_CHANGED_MEANWHILE: &str =
    "the file was changed by another program while it was written; nothing was written";

/// A test's stand-in for another program: what it runs between a library file's read and its
/// write, once.
#[cfg(test)]
pub(super) mod between {
    thread_local! {
        static NEXT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Runs `f` between the next write's read and its replace.
    pub fn set(f: impl FnOnce() + 'static) {
        NEXT.with(|n| *n.borrow_mut() = Some(Box::new(f)));
    }

    pub(in crate::app) fn run() {
        if let Some(f) = NEXT.with(|n| n.borrow_mut().take()) {
            f();
        }
    }
}

/// How an attempt to write a library file ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Wrote {
    Done,
    /// The writer had nothing to do, or the line was not what it expects: nothing was written.
    Nothing,
    /// It was refused, for this reason (said plainly).
    Refused(String),
}

/// Whether line `line` of a library file's text is the note naming `path`.
fn note_at(text: &str, dir: &Path, line: usize, path: &Path) -> bool {
    library::parse(text, dir)
        .entries
        .iter()
        .any(|e| e.line == line && same_path(&e.path, path))
}

fn move_source_row(
    text: &str,
    dir: &Path,
    line: usize,
    note: &Path,
) -> Option<(String, library::Entry)> {
    let content = text.split_inclusive('\n').nth(line.checked_sub(1)?)?;
    let entry = library::parse(text, dir)
        .entries
        .into_iter()
        .find(|entry| entry.line == line && same_path(&entry.path, note))?;
    Some((content.to_owned(), entry))
}

/// The note a drop between two rows goes just above, as the pane read it: its line in the
/// library file, the file it names and the heading path it is under.
#[derive(Clone, Copy, Debug)]
pub(super) struct Before<'a> {
    pub line: usize,
    pub note: &'a Path,
    pub section: &'a [String],
}

impl Before<'_> {
    /// Whether the library file's `text` still has this note on this line under this heading:
    /// a line number held from before another program changed the file can be another valid
    /// note, or the same note under another heading (review of #53, F2).
    fn holds(&self, text: &str, dir: &Path) -> bool {
        library::parse(text, dir).entries.iter().any(|e| {
            e.line == self.line
                && same_path(&e.path, self.note)
                && e.sections.len() == self.section.len()
                && e.sections
                    .iter()
                    .zip(self.section)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }
}

/// Whether a note line as written (`[Title](target)`, `<target>` or a bare path) links by a
/// whole path: from a root, a drive letter or a `file:` address.
fn whole_path(written: &str) -> bool {
    // The writer returned the body without its list marker. Parse it as a note row so a
    // path beginning with `#` still has the same meaning it had in the library file.
    let parsed = library::parse(&format!("- {written}"), Path::new(""));
    let Some(entry) = parsed.entries.first() else {
        return true;
    };
    let path = entry.path.to_string_lossy();
    entry.path.has_root()
        || path.starts_with('\\')
        || path
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("file:"))
        || matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
}

/// A name as a file name, by the one rule of the shared crate
/// ([`library::folder_name`]): nothing the file system refuses, no `%` for the reader to take for
/// `%20`, no dots at the end, not a name Windows keeps for devices. `None` when nothing is left
/// to name it by: no text, or nothing but characters that were replaced.
pub(super) fn file_stem_for(name: &str) -> Option<String> {
    let stem = library::folder_name(name);
    // `folder_name` always gives something: `Untitled` for no name, `_` for what was replaced.
    let no_name = name.trim().trim_end_matches(['.', ' ']).is_empty();
    let all_replaced = stem.chars().all(|c| c == '_') && !name.contains('_');
    (!no_name && !all_replaced).then_some(stem)
}

/// A new note's title as a file name: lower case with hyphens (D-075), then [`file_stem_for`].
pub(super) fn note_stem_for(title: &str) -> Option<String> {
    file_stem_for(&mdedit_core::split::note_slug(title))
}

/// `stem.md` in `dir`, or `stem 2.md`, `stem 3.md` … when that is taken.
pub(super) fn free_name(dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.md"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem} {n}.md")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Makes a new note `stem.md` in `dir` holding `text`, or `stem 2.md`, `stem 3.md` … when that
/// is taken, and gives its path. The file is made without replacing: a file that took the name
/// between the look for a free one and the write is left as it is, and the next name is tried
/// (release review 1.8.0, High 5).
fn create_free(dir: &Path, stem: &str, text: &str) -> std::io::Result<PathBuf> {
    let mut path = free_name(dir, stem);
    #[cfg(test)]
    between::run();
    for _ in 0..64 {
        match mdshared_app::files::create_new(&path, text.as_bytes()) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                path = free_name(dir, stem);
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "every name tried for the note was taken",
    ))
}

/// Removes the folders made for a note that could not be linked, deepest first, while they are
/// empty. A folder holding anything is left as it is.
fn remove_empty_folders(made: &[PathBuf]) {
    for folder in made {
        let _ = std::fs::remove_dir(folder);
    }
}

pub(super) fn library_attempt_on_disk<G>(
    file: &Path,
    dir: &Path,
    change: impl FnOnce(&str) -> Option<String>,
    ok: impl Fn(&Parsed, &Parsed) -> bool,
    check: impl FnOnce() -> Result<G, String>,
) -> Wrote {
    let _lock = match coordinated(|| library::LibraryLock::try_acquire(dir)) {
        Ok(lock) => lock,
        Err(e) => return Wrote::Refused(library_io_notice(e)),
    };
    let (text, bom) = match library_text(file) {
        Ok(read) => read,
        Err(why) => return Wrote::Refused(strings::library_failed(&why)),
    };
    let Some(new) = change(&text) else {
        return Wrote::Nothing;
    };
    if new.contains('\0') || !ok(&library::parse(&text, dir), &library::parse(&new, dir)) {
        return Wrote::Refused(strings::library_failed(
            "the file would not read back as its notes",
        ));
    }
    // A file grown past what the reader takes would be read as no group at all, its notes
    // gone from the pane (review of #53, F18).
    if new.len() + if bom { 3 } else { 0 } > library::MAX_FILE_BYTES {
        return Wrote::Refused(strings::library_failed(&format!(
            "the file would be larger than the {} KB the library reads",
            library::MAX_FILE_BYTES / 1024
        )));
    }
    #[cfg(test)]
    between::run();
    let _guard = match check() {
        Ok(guard) => guard,
        Err(why) => return Wrote::Refused(why),
    };
    if let Err(e) = coordinated(|| {
        // Recheck on every attempt, including after waiting for a target writer.
        if !library_text(file)
            .is_ok_and(|(current, current_bom)| current == text && current_bom == bom)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                LIBRARY_CHANGED_MEANWHILE,
            ));
        }
        library_put_text(file, &new, bom)
    }) {
        return Wrote::Refused(library_io_notice(e));
    }
    Wrote::Done
}
impl App {
    /// The name of the group whose library file is `file`.
    fn library_group_name(&self, file: &Path) -> String {
        self.docs
            .library
            .groups
            .iter()
            .find(|g| same_path(&g.file, file))
            .map(|g| g.name.clone())
            .unwrap_or_default()
    }

    /// Whether (x, y) is in the notes library's list: the pane shows it, below its head.
    pub(super) fn library_pane_at(&self, x: f32, y: f32) -> bool {
        self.ui.panes.files
            && self.ui.library.on
            && self
                .areas
                .files
                .is_some_and(|r| crate::library_pane::list(r).contains(x, y))
    }

    /// The library read again, and the pane's rows made from it. Read whatever the stamps say:
    /// a write of the same length within the clock's tick leaves a file's stamp as it was, and
    /// the pane kept the old name (seen on Windows CI).
    pub(super) fn library_changed(&mut self) {
        match self.library_dir() {
            Some(dir) => {
                self.library_hold_read(crate::library_pane::read_library_now(&dir));
                self.library_times_start();
            }
            None => self.docs.forget_library(),
        }
        self.library_rows();
        self.redraw();
    }

    /// A library file the window may write: not while a tab holds changes to it that are not
    /// saved, which the tab's next save would undo.
    pub(super) fn library_file_free(&self, file: &Path) -> Result<(), String> {
        match self
            .docs
            .tabs
            .iter()
            .find(|d| d.modified() && d.path.as_deref().is_some_and(|p| same_path(p, file)))
        {
            Some(open) => Err(strings::library_unsaved(&open.name())),
            None => Ok(()),
        }
    }

    /// Commits only the changes to the order just read. Display the merged order the toolkit
    /// wrote, so the next action starts from what is now shared with the other app.
    pub(super) fn library_commit_order(
        &mut self,
        dir: &Path,
        stamp: mdshared_app::files::FileStamp,
        read: &library::order::Order,
        order: &library::order::Order,
    ) {
        let (dir, read, order) = (dir.to_owned(), read.clone(), order.clone());
        let work = move || {
            let (order, warning) = commit_order_on_disk(&dir, &read, &order);
            super::plan_write::SplitWork::ListingEdited(Box::new(move |app, present| {
                if let Some(why) = warning {
                    app.docs.fail_toast(&why);
                } else if present && app.docs.library.dir == dir {
                    // A write after ours still has to be noticed at the next poll.
                    app.library_accept_order(order, stamp);
                    app.docs.rearrange_library();
                    app.library_build();
                } else {
                    app.library_after_disk_change(None, u64::MAX);
                }
            }))
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            if let super::plan_write::SplitWork::ListingEdited(deliver) = work() {
                deliver(self, true);
            }
        } else if !self.disk_busy() {
            self.start_split_work(work);
        }
    }

    /// Rewrites a library file. `change` makes the new text from the old, or `None` when there
    /// is nothing to do; `ok` is given the notes of the old text and of the new and must agree
    /// that the new one is the old plus the change. Nothing is said here: the caller decides.
    /// The paths inside the file resolve against the library folder the pane shows.
    pub(super) fn library_attempt(
        &mut self,
        file: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
    ) -> Wrote {
        let dir = self.docs.library.dir.clone();
        self.library_attempt_at(file, &dir, change, ok)
    }

    /// [`library_attempt`](Self::library_attempt) with the library folder its lines resolve
    /// against given, so a plan writes its links against the folder it was made from even when
    /// the setting changed while it was open.
    pub(super) fn library_attempt_at(
        &mut self,
        file: &Path,
        dir: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
    ) -> Wrote {
        self.library_attempt_checked(file, dir, change, ok, || Ok(()))
    }

    fn library_attempt_checked<G>(
        &mut self,
        file: &Path,
        dir: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
        check: impl FnOnce() -> Result<G, String>,
    ) -> Wrote {
        if let Err(why) = self.library_file_free(file) {
            return Wrote::Refused(why);
        }
        let turn = self.library_opens.writer_turn();
        #[cfg(test)]
        let _turn = turn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(not(test))]
        let Ok(_turn) = turn.try_lock() else {
            return Wrote::Refused(strings::LIBRARY_WRITE_BUSY.into());
        };
        let result = library_attempt_on_disk(file, dir, change, ok, check);
        if matches!(result, Wrote::Done) {
            self.library_changed();
        }
        result
    }

    /// [`library_attempt`](Self::library_attempt) with a refusal said in a toast.
    pub(super) fn library_write(
        &mut self,
        file: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
    ) -> bool {
        match self.library_attempt(file, change, ok) {
            Wrote::Done => true,
            Wrote::Nothing => false,
            Wrote::Refused(why) => {
                self.docs.set_toast(&why);
                false
            }
        }
    }

    // ---- the menus ---------------------------------------------------------------------------

    /// A right-click on row `i`: the pane's row moves to it and its menu opens.
    pub(super) fn library_row_menu(&mut self, i: usize, x: f32, y: f32, cues: bool) {
        let Some(row) = self.ui.library.rows.get(i).cloned() else {
            return;
        };
        if row.kind == Kind::Editing {
            return;
        }
        self.ui.library.cursor = self.ui.library.group_file(i);
        self.ui.library.set_cur(i);
        use super::disk_scan::{ReadLane, cancelled};
        self.cancel_workflow_read(ReadLane::LibraryMenu);
        self.render_library_row_menu(i, &row, x, y, cues, false);
        let Some(active) = self
            .docs
            .active_doc()
            .filter(|_| matches!(row.kind, Kind::Group | Kind::Section))
        else {
            return;
        };
        let Some(path) = active.path.clone() else {
            return;
        };
        let id = active.id;
        let opening_path = path.clone();
        let revision = self.library_read_revision;
        let row_id = self.ui.library.id_at(i);
        let serial = self.ui.popup.as_ref().map(|popup| popup.serial);
        let Some(dir) = self.library_dir() else {
            return;
        };
        self.read_for_workflow(
            ReadLane::LibraryMenu,
            move |stop| {
                let Some(read) = crate::library_pane::read_library_for_commit(&dir) else {
                    return false;
                };
                if cancelled(stop).is_err() {
                    return false;
                }
                let path = canonical_or_absolute(&path);
                !read
                    .library
                    .entries()
                    .take_while(|_| cancelled(stop).is_ok())
                    .any(|(_, listed)| canonical_or_absolute(&listed.path) == path)
            },
            move |app, can_add| {
                if !can_add
                    || app.library_read_revision != revision
                    || app.ui.popup.as_ref().map(|popup| popup.serial) != serial
                    || app.ui.library.id_at(i) != row_id
                    || !app
                        .docs
                        .active_doc()
                        .is_some_and(|d| d.id == id && d.path.as_ref() == Some(&opening_path))
                {
                    return;
                }
                if let Some(item) = app.ui.popup.as_mut().and_then(|popup| {
                    popup
                        .root_mut()
                        .items
                        .iter_mut()
                        .find(|item| item.id == Act::Library(LibAct::AddOpen, i))
                }) {
                    item.enabled = true;
                    app.redraw();
                }
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_library_row_menu(
        &mut self,
        i: usize,
        row: &Row,
        x: f32,
        y: f32,
        cues: bool,
        can_add: bool,
    ) {
        let notes = crate::library_pane::notes_under(&self.docs.library, row).len();
        let menu = overlays::library_row_menu_with_ai(
            &row.kind,
            row.home.as_deref(),
            i,
            can_add,
            notes,
            x + 2.0,
            y + 2.0,
            false,
        );
        self.ui.popup = Some(Popup::with_cues(PopupKind::LibraryRow(i), menu, cues));
    }

    /// The Notes head's sort menu, below its button: every sort, the one in use ticked.
    pub(super) fn library_sort_menu(&mut self, x: f32, y: f32, cues: bool) {
        let menu = overlays::library_sort_menu(self.docs.library_order.sort, x, y);
        self.ui.popup = Some(Popup::with_cues(PopupKind::LibrarySort, menu, cues));
    }

    /// The menu of the pane's empty space, at the pointer, or below the Notes head's plus button.
    pub(super) fn library_empty_menu(&mut self, x: f32, y: f32, align_right: bool, cues: bool) {
        let has_file = self.docs.active_doc().is_some_and(|d| d.path.is_some());
        let menu = overlays::library_empty_menu(has_file, x, y, align_right);
        self.ui.popup = Some(Popup::with_cues(PopupKind::LibraryEmpty, menu, cues));
    }

    /// What a menu item of the pane does, to row `i`.
    pub(super) fn library_act(&mut self, op: LibAct, i: usize) {
        match op {
            LibAct::AiTask => self.task_from_library(i),
            LibAct::NewGroup => {
                let at = self.ui.library.rows.len();
                let dir = self.library_dir().unwrap_or_default();
                self.library_start(EditKind::NewGroup, at, 0, dir, "");
            }
            LibAct::RevealFolder => {
                let Some(dir) = self.library_dir() else {
                    self.docs.set_toast(strings::LIBRARY_NO_FOLDER);
                    return;
                };
                self.library_load();
                match self.docs.library.groups.first() {
                    Some(g) => {
                        platform::reveal_in_file_manager(&g.file);
                    }
                    None if dir.is_dir() => {
                        platform::reveal_in_file_manager(&dir);
                    }
                    None => self.docs.set_toast(strings::LIBRARY_NO_FOLDER_YET),
                }
            }
            LibAct::Refresh => {
                self.docs.forget_library();
                self.library_changed();
            }
            _ => {
                let Some(row) = self.ui.library.rows.get(i).cloned() else {
                    return;
                };
                let Some(file) = self.ui.library.group_file(i) else {
                    return;
                };
                self.library_row_act(op, i, &row, &file);
            }
        }
    }

    fn library_row_act(&mut self, op: LibAct, i: usize, row: &Row, file: &Path) {
        let section = row.section.clone();
        match (op, &row.kind) {
            (LibAct::Open, Kind::Note { .. }) => self.library_row(i),
            (LibAct::OpenOther, Kind::Note { path, .. }) => {
                if self.open_note(path) {
                    self.command(C::ShowInOtherPane);
                }
            }
            (LibAct::Rename, Kind::Group) => {
                self.library_start(
                    EditKind::RenameGroup,
                    i,
                    row.depth,
                    file.to_path_buf(),
                    &row.label,
                );
            }
            (LibAct::Rename, Kind::Section) => {
                self.library_start_in(EditKind::RenameSection, i, row, file, &row.label);
            }
            (LibAct::Rename, Kind::Note { .. }) => {
                self.library_start_in(EditKind::RenameNote, i, row, file, &row.label);
            }
            (LibAct::RenameFile, Kind::Group) => {
                let stem = file
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.library_start(
                    EditKind::RenameFile,
                    i,
                    row.depth,
                    file.to_path_buf(),
                    &stem,
                );
            }
            (LibAct::SetHome, Kind::Group) => self.library_choose_group_home(file),
            (LibAct::ClearHome, Kind::Group) => self.library_clear_group_home(file),
            (LibAct::MoveNotes, Kind::Group) => self.move_open_group(file),
            (LibAct::MarkdownNote, Kind::Group) => self.note_open_group(file),
            (LibAct::NewNote, Kind::Group | Kind::Section) => {
                self.library_start_in(EditKind::NewNote, i + 1, row, file, "");
            }
            (LibAct::NewSection, Kind::Group | Kind::Section) => {
                self.library_start_in(EditKind::NewSection, i + 1, row, file, "");
            }
            (LibAct::AddOpen, Kind::Group | Kind::Section) => self.library_put(file, &section),
            (LibAct::MoveTo, Kind::Note { path, line, .. }) => {
                self.ui.library.set_cur(i);
                let Some(dir) = self.library_dir() else {
                    return;
                };
                let revision = self.library_read_revision;
                let selected = self.ui.library.id_at(i);
                let moving = Moving {
                    file: file.to_path_buf(),
                    line: *line,
                    title: row.label.clone(),
                    note: path.clone(),
                };
                self.read_for_workflow(
                    super::disk_scan::ReadLane::LibraryMove,
                    move |_| crate::library_pane::read_library_for_commit(&dir),
                    move |app, read| {
                        if app.library_read_revision != revision
                            || app.ui.library.id_at(i) != selected
                            || app.ui.dialog.is_some()
                            || app.ui.settings.is_some()
                            || app.palette.open.is_some()
                        {
                            return;
                        }
                        let Some(read) = read else {
                            app.docs
                                .fail_toast("The library changed. Open Move to again.");
                            app.redraw();
                            return;
                        };
                        if app.library_dir().as_deref() != Some(read.library.dir.as_path()) {
                            return;
                        }
                        app.library_hold_read(read);
                        app.ui.library.moving = Some(moving);
                        app.palette
                            .open_library_move(&app.docs, &app.ui, &mut app.macros);
                        app.redraw();
                    },
                );
            }
            (LibAct::FindFile, Kind::Note { path, line, .. }) => {
                self.library_find_file(file, *line, &row.label, path);
            }
            (LibAct::CopyPath, Kind::Group) => self.library_copy_path(file),
            (LibAct::CopyPath, Kind::Note { path, .. }) => self.library_copy_path(path),
            (LibAct::Reveal, Kind::Group) => {
                platform::reveal_in_file_manager(file);
            }
            (LibAct::Reveal, Kind::Note { path, .. }) => {
                platform::reveal_in_file_manager(path);
            }
            (LibAct::GoToLine, Kind::Note { line, .. }) => {
                self.library_go_to(file, Some(*line), &[])
            }
            (LibAct::GoToLine, Kind::Section) => self.library_go_to(file, None, &section),
            (LibAct::EditFile, Kind::Group) => self.open(file),
            (LibAct::Remove, Kind::Note { path, line, .. }) => {
                self.library_remove_note(file, *line, path, &row.label);
            }
            (LibAct::Remove, Kind::Section) => self.library_ask_remove(file, section),
            (LibAct::DeleteFile, Kind::Group) => self.library_ask_delete(file),
            _ => {}
        }
    }

    fn library_copy_path(&mut self, path: &Path) {
        if platform::set_clipboard_text(&path.display().to_string()) {
            self.docs.confirm_toast("Path copied");
        }
    }

    /// Opens a library file with the caret on a note's line, or on a section's heading.
    fn library_go_to(&mut self, file: &Path, line: Option<usize>, section: &[String]) {
        let file = file.to_owned();
        let section = section.to_vec();
        self.read_for_workflow(
            super::disk_scan::ReadLane::NoteOpen,
            move |stop| {
                let resolved = canonical_or_absolute(&file);
                super::disk_scan::cancelled(stop).ok()?;
                let line = line.or_else(|| {
                    let bytes = crate::library_pane::read_regular_bounded(
                        &resolved,
                        library::MAX_FILE_BYTES,
                    )
                    .ok()?;
                    library::section_line(&mdshared_app::files::decode(&bytes).0, &section)
                });
                Some((resolved, line))
            },
            |app, prepared| {
                if let Some((file, line)) = prepared {
                    app.open_checked_note(file, super::library::NoteOpen::Tab);
                    if let Some(line) = line {
                        app.docs.go_to_or_wait(line, 1);
                    }
                    app.redraw();
                }
            },
        );
    }

    // ---- the name box ------------------------------------------------------------------------

    /// Starts typing a name for a group, or a file, or the new group.
    fn library_start(&mut self, kind: EditKind, at: usize, depth: u16, file: PathBuf, text: &str) {
        let edit = Edit {
            kind,
            at,
            depth,
            file,
            section: Vec::new(),
            line: 0,
            note: PathBuf::new(),
        };
        self.library_begin(edit, text);
    }

    /// Starts typing a name for what `row` is, or for what goes under it.
    fn library_start_in(&mut self, kind: EditKind, at: usize, row: &Row, file: &Path, text: &str) {
        let (line, note) = match &row.kind {
            Kind::Note { path, line, .. } => (*line, path.clone()),
            _ => (0, PathBuf::new()),
        };
        let depth = match kind {
            EditKind::NewNote | EditKind::NewSection => row.depth + 1,
            _ => row.depth,
        };
        let edit = Edit {
            kind,
            at,
            depth,
            file: file.to_path_buf(),
            section: row.section.clone(),
            line,
            note,
        };
        self.library_begin(edit, text);
    }

    fn library_begin(&mut self, edit: Edit, text: &str) {
        let at = edit.at;
        self.ui.library.start_edit(edit, text, &self.docs.library);
        self.ui.library.reveal(at);
        self.ui.focus_field(BarField::Library);
        self.caret_reset();
        self.redraw();
    }

    /// Enter, or a click elsewhere: the name is used.
    pub(super) fn library_edit_commit(&mut self) {
        let Some(edit) = self.ui.library.edit.clone() else {
            return;
        };
        let name = self.ui.library.field.text().trim().to_string();
        self.library_edit_cancel();
        if name.is_empty() {
            return;
        }
        match edit.kind {
            EditKind::RenameGroup => self.library_rename_group(&edit.file, &name),
            EditKind::RenameSection => {
                self.library_rename_section(&edit.file, &edit.section, &name);
                // The keyboard's row is the section still, under the name it has now.
                let mut renamed = edit.section.clone();
                if let Some(last) = renamed.last_mut() {
                    *last = name.clone();
                }
                let key = crate::library_pane::key_of(&edit.file, &renamed);
                if self.ui.library.cur.is_some() {
                    self.ui
                        .library
                        .follow(crate::library_pane::RowId::Fold(key));
                }
            }
            EditKind::RenameNote => {
                self.library_rename_note(&edit.file, edit.line, &edit.note, &name)
            }
            EditKind::RenameFile => self.library_rename_file(&edit.file, &name),
            EditKind::NewGroup => self.library_new_group(&name),
            EditKind::NewSection => self.library_new_section(&edit.file, &edit.section, &name),
            EditKind::NewNote => self.library_new_note(&edit.file, &edit.section, &name),
        }
        self.redraw();
    }

    /// Escape: the name is dropped and the rows are the files' again.
    pub(super) fn library_edit_cancel(&mut self) {
        let menu = self.library_menu_row();
        self.ui.library.stop_edit();
        self.ui.drop_library_field_focus();
        self.ui.library.build(&self.docs.library);
        self.library_menu_check(menu);
        self.caret_reset();
        self.redraw();
    }

    // ---- the writes --------------------------------------------------------------------------

    pub(super) fn library_rename_group(&mut self, file: &Path, name: &str) {
        let want = name.trim().to_string();
        self.library_write(
            file,
            |t| library::set_group_name(t, name),
            |b, a| a.name.as_deref() == Some(want.as_str()) && a.entries.len() == b.entries.len(),
        );
    }

    pub(super) fn library_rename_section(&mut self, file: &Path, section: &[String], name: &str) {
        self.library_write(
            file,
            |t| {
                let line = library::section_line(t, section)?;
                library::rename_section(t, line, name)
            },
            |b, a| a.sections.len() == b.sections.len() && a.entries.len() == b.entries.len(),
        );
    }

    pub(super) fn library_rename_note(
        &mut self,
        file: &Path,
        line: usize,
        note: &Path,
        name: &str,
    ) {
        let dir = self.docs.library.dir.clone();
        let want = name.replace(['[', ']'], "").trim().to_string();
        self.library_write(
            file,
            |t| {
                if !note_at(t, &dir, line, note) {
                    return None;
                }
                library::rename_note(t, line, name)
            },
            |b, a| {
                a.entries.len() == b.entries.len()
                    && a.entries
                        .iter()
                        .find(|e| e.line == line)
                        .is_some_and(|e| e.title == want)
            },
        );
    }

    /// Renames the library file itself (its group keeps its name): the order the groups are
    /// listed in follows the file names.
    pub(super) fn library_rename_file(&mut self, file: &Path, name: &str) {
        if let Err(why) = self.library_file_free(file) {
            self.docs.set_toast(&why);
            return;
        }
        if let Some(open) = self
            .docs
            .tabs
            .iter()
            .find(|d| d.path.as_deref().is_some_and(|p| same_path(p, file)))
        {
            let name = open.name();
            self.docs.set_toast(&strings::library_busy_file(&name));
            return;
        }
        let Some(stem) = file_stem_for(name) else {
            self.docs.set_toast(&strings::library_not_a_name(name));
            return;
        };
        let to = file.with_file_name(format!("{stem}.md"));
        if to.file_name() == file.file_name() {
            return;
        }
        if to.exists()
            && !(same_path(&to, file)
                && crate::docs::same_file_identity(file, &to).unwrap_or(false))
        {
            self.docs
                .set_toast(&strings::library_exists(&format!("{stem}.md")));
            return;
        }
        #[cfg(test)]
        between::run();
        // The destination can change after the identity check. Let the OS refuse replacement.
        let renamed = (|| {
            let dir = file.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
            let _lock = library::LibraryLock::try_acquire(dir)?;
            crate::docs::move_no_replace(file, &to)
        })();
        if let Err(e) = renamed {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                self.docs
                    .set_toast(&strings::library_exists(&format!("{stem}.md")));
            } else {
                self.docs.fail_toast(&library_io_notice(e));
            }
            return;
        }
        self.ui.library.cursor = Some(to);
        self.library_changed();
    }

    /// "Set the group's folder…": a folder picker, starting on the folder the group has or the
    /// library folder, then the group's `home:` line names the folder chosen.
    fn library_choose_group_home(&mut self, file: &Path) {
        let start = self
            .docs
            .library
            .groups
            .iter()
            .find(|g| same_path(&g.file, file))
            .and_then(|g| g.home.clone())
            .filter(|d| d.is_dir())
            .or_else(|| self.library_dir().filter(|d| d.is_dir()))
            .or_else(|| self.start_dir());
        #[cfg(windows)]
        if let Some(dir) = platform::pick_folder(start.as_deref()) {
            self.library_group_home_picked(file, dir);
        }
        #[cfg(not(windows))]
        if !self.dialog_busy {
            self.dialog_busy = true;
            let wake = self.docs.waker();
            let file = file.to_path_buf();
            platform::pick_folder_async(start.as_deref(), move |dir| {
                wake(Wake::Dialog(Picked::GroupHome(file, dir)));
            });
        }
    }

    /// The folder picker answered: the group's `home:` line names `dir`, relative to the library
    /// folder when it is inside it and by its whole path otherwise. Nothing on disk moves.
    pub(super) fn library_group_home_picked(&mut self, file: &Path, dir: PathBuf) {
        // A7: a group whose folder is the library folder writes `.md` files there, and the reader
        // takes each for a library file. The picker cannot make one.
        if self
            .library_dir()
            .is_some_and(|root| same_folder(&dir, &root))
        {
            self.docs.set_toast(strings::LIBRARY_HOME_IS_LIBRARY);
            return;
        }
        let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let home = crate::library_pane::link_path(&base, &dir);
        let want = canonical_or_absolute(&dir);
        let done = self.library_write(
            file,
            |t| library::set_group_home(t, &home),
            |b, a| {
                a.entries.len() == b.entries.len()
                    && a.home
                        .as_deref()
                        .is_some_and(|h| same_path(&canonical_or_absolute(h), &want))
            },
        );
        if done {
            let group = self.library_group_name(file);
            self.docs
                .set_toast(&strings::library_home_now(&group, &dir.to_string_lossy()));
        }
    }

    /// "Clear the group's folder": the `home:` line goes and the notes are left where they are.
    fn library_clear_group_home(&mut self, file: &Path) {
        let done = self.library_write(file, library::clear_group_home, |b, a| {
            b.home.is_some() && a.home.is_none() && a.entries.len() == b.entries.len()
        });
        if done {
            let group = self.library_group_name(file);
            self.docs.set_toast(&strings::library_home_cleared(&group));
        }
    }

    /// Makes a library file for a new group, with the group's name on it and the folder its
    /// notes are written in (`home:`), named for the group.
    pub(super) fn library_new_group(&mut self, name: &str) {
        let Some(dir) = self.library_dir() else {
            self.docs.set_toast(strings::LIBRARY_NO_FOLDER);
            return;
        };
        let Some(stem) = file_stem_for(name) else {
            self.docs.set_toast(&strings::library_not_a_name(name));
            return;
        };
        let Some(text) = library::new_group_with_home(name, Some(Path::new(&stem))) else {
            return;
        };
        let file = dir.join(format!("{stem}.md"));
        if file.exists() {
            self.docs
                .set_toast(&strings::library_exists(&format!("{stem}.md")));
            return;
        }
        let read = library::parse(&text, &dir);
        if read.name.as_deref() != Some(name.trim()) || read.home.is_none() {
            self.docs.fail_toast(&strings::library_failed(
                "the file would not read back as its notes",
            ));
            return;
        }
        // A new file, made without replacing: a file of that name that appeared since the look
        // above is refused, not written over (audit 4, RB3).
        let created = (|| {
            std::fs::create_dir_all(&dir)?;
            let _lock = library::LibraryLock::try_acquire(&dir)?;
            mdshared_app::files::create_new(&file, text.as_bytes())
        })();
        if let Err(e) = created {
            let why = if e.kind() == std::io::ErrorKind::AlreadyExists {
                strings::library_exists(&format!("{stem}.md"))
            } else {
                library_io_notice(e)
            };
            self.docs.set_toast(&why);
            return;
        }
        self.ui.library.cursor = Some(file);
        self.library_changed();
    }

    pub(super) fn library_new_section(&mut self, file: &Path, parent: &[String], name: &str) {
        self.library_write(
            file,
            |t| library::add_section(t, parent, name),
            |b, a| a.sections.len() == b.sections.len() + 1 && a.entries.len() == b.entries.len(),
        );
    }

    /// Makes `<name>.md` in the folder its group's `home:` line names, one folder deeper for
    /// each heading of `section`, lists it under that heading by a link relative to the library
    /// folder when it is inside it, and opens it. A group with no `home:` line gets one in the
    /// same write, naming a folder derived from its file name; nothing already on disk moves.
    /// The note is made only once the library file may be written, and taken away again with
    /// the folders made for it if the link could not be.
    pub(super) fn library_new_note(&mut self, file: &Path, section: &[String], name: &str) {
        if let Err(why) = self.library_file_free(file) {
            self.docs.set_toast(&why);
            return;
        }
        let Some(stem) = note_stem_for(name) else {
            self.docs.set_toast(&strings::library_not_a_name(name));
            return;
        };
        let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let own = file
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        // Read as the write will read it: a byte order mark set aside, so the group's heading is
        // its first line and its `home:` line is found (audit 4, F17).
        let text = match library_text(file) {
            Ok((text, _)) => text,
            Err(why) => {
                self.docs.fail_toast(&strings::library_failed(&why));
                return;
            }
        };
        let parsed = library::parse(&text, &base);
        // A group with no `home:` line gets one the first time a note is made in it (decision
        // 10), named for the group as its heading writes it, so the folder reads in Explorer as
        // the group reads in the pane. The line is relative to the library folder, so a library
        // that moves keeps working.
        let (home, new_home) = match parsed.home {
            Some(home) => {
                // A7: a `home:` that is the library folder itself (written by hand, or by an
                // older version) would put this note in the library as a library file.
                if self
                    .library_dir()
                    .is_some_and(|root| same_folder(&home, &root))
                {
                    self.docs.set_toast(strings::LIBRARY_HOME_IS_LIBRARY);
                    return;
                }
                (home, None)
            }
            None => {
                let named = parsed.name.as_deref().unwrap_or(&own);
                let folder = PathBuf::from(library::folder_name(named));
                (base.join(&folder), Some(folder))
            }
        };
        let dir = library::note_folder(&home, section);
        // The folders this note has to make, deepest first, so a refused link can take them
        // away again while they are empty.
        let mut made = Vec::new();
        let mut at = dir.as_path();
        while !at.exists() {
            made.push(at.to_path_buf());
            match at.parent() {
                Some(parent) => at = parent,
                None => break,
            }
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            remove_empty_folders(&made);
            self.docs
                .fail_toast(&strings::library_home_failed(&e.to_string()));
            return;
        }
        let heading = name.replace(['[', ']'], "");
        let body = format!("# {}\n", heading.trim());
        let note = match create_free(&dir, &stem, &body) {
            Ok(note) => note,
            Err(e) => {
                remove_empty_folders(&made);
                self.docs
                    .fail_toast(&strings::library_failed(&e.to_string()));
                return;
            }
        };
        let link = crate::library_pane::link_path(&base, &note);
        let done = self.library_write(
            file,
            |t| {
                let with_home = match &new_home {
                    Some(folder) => {
                        library::set_group_home(t, folder).unwrap_or_else(|| t.to_string())
                    }
                    None => t.to_string(),
                };
                Some(library::add_note_in_group(&with_home, section, name, &link))
            },
            // The `home:` line it meant to write is there too: without it the note would sit in a
            // folder its group does not name (audit 4, F17).
            |b, a| {
                a.entries.len() == b.entries.len() + 1 && (new_home.is_none() || a.home.is_some())
            },
        );
        if done {
            if new_home.is_some() {
                let group = self.library_group_name(file);
                self.docs
                    .set_toast(&strings::library_home_now(&group, &home.to_string_lossy()));
            }
            self.open(&note);
        } else {
            self.docs.fail_toast(&format!(
                "Could not list the new note. The file was kept at {}.",
                note.display()
            ));
        }
    }

    /// Takes a note out of the library file. One line goes; the note itself is not touched.
    pub(super) fn library_remove_note(
        &mut self,
        file: &Path,
        line: usize,
        note: &Path,
        title: &str,
    ) {
        let dir = self.docs.library.dir.clone();
        let done = self.library_write(
            file,
            |t| {
                if !note_at(t, &dir, line, note) {
                    return None;
                }
                library::remove_note(t, line)
            },
            |b, a| a.entries.len() + 1 == b.entries.len(),
        );
        if done {
            let group = self.library_group_name(file);
            self.docs
                .set_toast(&strings::library_took_out(title, &group));
        }
    }

    /// Asks before a section goes, saying how many notes go with it.
    fn library_ask_remove(&mut self, file: &Path, section: Vec<String>) {
        let notes = self
            .docs
            .library
            .groups
            .iter()
            .find(|g| same_path(&g.file, file))
            .map_or(0, |g| {
                g.entries
                    .iter()
                    .filter(|e| e.sections.starts_with(&section))
                    .count()
            });
        let name = section.last().cloned().unwrap_or_default();
        self.ui.library.removing = Some(Removal {
            file: file.to_path_buf(),
            section,
        });
        self.open_dialog(DialogKind::LibraryRemove);
        if let Some(d) = self.ui.dialog.as_mut() {
            d.subject = strings::library_remove_body(&name, notes);
        }
    }

    /// The answer to the question about removing a section: button 0 is "Remove".
    pub(super) fn library_remove_answer(&mut self, n: usize) {
        let removal = self.ui.library.removing.take();
        self.close_dialog();
        let (Some(r), 0) = (removal, n) else {
            return;
        };
        self.library_write(
            &r.file,
            |t| {
                let line = library::section_line(t, &r.section)?;
                library::remove_section(t, line)
            },
            |b, a| a.sections.len() < b.sections.len() && a.entries.len() <= b.entries.len(),
        );
    }

    /// Whether `file` is one of the library folder's own Markdown files: a regular file that is
    /// directly in the folder (as the folder is really spelled, so a link out of it does not
    /// count) and ends in `.md`. The only files the window ever deletes.
    pub(super) fn library_own_file(&self, file: &Path) -> bool {
        file.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            && self
                .library_dir()
                .zip(file.parent())
                .is_some_and(|(dir, parent)| same_path(&dir, parent))
    }

    fn library_delete_dir(&mut self, file: &Path) -> Option<PathBuf> {
        if let Err(why) = self.library_file_free(file) {
            self.docs.set_toast(&why);
            return None;
        }
        if !self.library_own_file(file) {
            self.docs.set_toast(strings::LIBRARY_NOT_IN_FOLDER);
            return None;
        }
        self.library_dir()
    }

    fn library_check_delete(&mut self, file: PathBuf, approved: Option<DeleteApproval>) {
        let Some(dir) = self.library_delete_dir(&file) else {
            return;
        };
        let origin =
            super::disk_scan::WindowOrigin::of(self, super::disk_scan::ReadLane::DeletePrepare);
        let wake = self.docs.waker();
        self.delete_job = None;
        match self.delete_worker.start(
            "library-delete",
            move || wake(Wake::LibraryDeleteChecked),
            move |stop| {
                let result = delete_snapshot(&dir, &file, stop);
                DeleteResult::Checked(Box::new(DeleteWork {
                    origin,
                    dir,
                    approved,
                    result,
                }))
            },
        ) {
            Ok(scan) => self.delete_job = Some(scan),
            Err(e) => self
                .docs
                .fail_toast(&strings::library_failed(&e.to_string())),
        }
        self.library_wait_delete_fixture();
    }

    fn library_wait_delete_fixture(&mut self) {
        // Offscreen screenshots and tests have no window event loop. Both still use the worker.
        if (cfg!(test) || self.args.shot.is_some())
            && let Some(work) = self.delete_job.take().and_then(|job| job.wait())
        {
            self.library_accept_delete(work);
        }
    }

    fn library_accept_delete(&mut self, result: DeleteResult) {
        match result {
            DeleteResult::Checked(work) => self.library_finish_delete(*work),
            DeleteResult::Committed(result, revision, origin) => {
                self.delete_busy = false;
                let present = origin.current(self, super::disk_scan::ReadLane::WorkflowWrite);
                match *result {
                    Ok((message, read)) => {
                        self.library_after_disk_change(read.filter(|_| present), revision);
                        self.workflow_refresh_tabs();
                        self.docs.confirm_toast(&message);
                    }
                    Err(why) => {
                        // A failed Unix disposition can leave the file in recovery.
                        self.library_after_disk_change(None, revision);
                        self.workflow_refresh_tabs();
                        self.docs.fail_toast(&why);
                    }
                }
                self.resume_disk_exit();
            }
        }
    }

    /// Asks from a fresh, complete listing and an identity checked on a worker.
    fn library_ask_delete(&mut self, file: &Path) {
        self.library_check_delete(file.to_owned(), None);
    }

    pub(super) fn library_take_delete(&mut self) {
        if let Some(work) = self.delete_job.as_ref().and_then(Scan::take) {
            self.delete_job = None;
            self.library_accept_delete(work);
        }
    }

    fn library_finish_delete(&mut self, work: DeleteWork) {
        if !work
            .origin
            .current(self, super::disk_scan::ReadLane::DeletePrepare)
            || self.library_dir().as_ref() != Some(&work.dir)
            || self.ui.dialog.is_some()
            || self.ui.settings.is_some()
            || self.task_is_open()
            || self.move_is_open()
        {
            return;
        }
        let (current, name, notes, revisions) = match work.result {
            Ok(result) => result,
            Err(why) => {
                self.docs.fail_toast(&why);
                return;
            }
        };
        if self.library_delete_dir(&current.file).is_none() {
            return;
        }
        if let Some(approved) = work.approved {
            if approved.identity == current.identity && approved.bytes == current.bytes {
                drop(approved);
                let wake = self.docs.waker();
                let turn = self.library_opens.writer_turn();
                self.delete_busy = true;
                let revision = self.library_read_revision;
                let origin = super::disk_scan::WindowOrigin::of(
                    self,
                    super::disk_scan::ReadLane::WorkflowWrite,
                );
                match self.delete_worker.start(
                    "library-delete",
                    move || wake(Wake::LibraryDeleteChecked),
                    move |_| {
                        let _turn = turn
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        DeleteResult::Committed(
                            Box::new(on_disk_writer(|| {
                                delete_commit(current, &name, &revisions).map(|message| {
                                    (
                                        message,
                                        crate::library_pane::read_library_for_commit(&work.dir),
                                    )
                                })
                            })),
                            revision,
                            Box::new(origin),
                        )
                    },
                ) {
                    Ok(job) => self.delete_job = Some(job),
                    Err(e) => {
                        self.delete_busy = false;
                        self.docs
                            .fail_toast(&strings::library_failed(&e.to_string()));
                    }
                }
                self.library_wait_delete_fixture();
            } else {
                self.library_delete_question(current, &name, notes, true);
            }
        } else {
            self.library_delete_question(current, &name, notes, false);
        }
    }

    fn library_delete_question(
        &mut self,
        approval: DeleteApproval,
        name: &str,
        notes: usize,
        changed: bool,
    ) {
        let shown = approval
            .file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let body = strings::library_delete_body(name, &shown, notes);
        self.ui.library.deleting = Some(approval);
        self.open_dialog(DialogKind::LibraryDelete);
        if let Some(d) = self.ui.dialog.as_mut() {
            d.subject = if changed {
                format!("The file changed. Review it before deleting.\n\n{body}")
            } else {
                body
            };
        }
    }

    /// The answer to the question about deleting a library file: button 0 is "Delete".
    pub(super) fn library_delete_answer(&mut self, n: usize) {
        let approved = self.ui.library.deleting.take();
        self.close_dialog();
        if let (Some(approved), 0) = (approved, n) {
            self.library_check_delete(approved.file.clone(), Some(approved));
        }
    }

    /// The isolated demo and command tests use the same checked snapshot.
    pub(super) fn library_delete_file(&mut self, file: &Path) -> bool {
        let Some(dir) = self.library_delete_dir(file) else {
            return false;
        };
        let (approval, group, _, revisions) =
            match delete_snapshot(&dir, file, &AtomicBool::new(false)) {
                Ok(result) => result,
                Err(why) => {
                    self.docs.fail_toast(&why);
                    return false;
                }
            };
        let result = {
            let turn = self.library_opens.writer_turn();
            #[cfg(test)]
            let _turn = turn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            #[cfg(not(test))]
            let Ok(_turn) = turn.try_lock() else {
                return self.library_show_delete(Err(strings::LIBRARY_WRITE_BUSY.into()));
            };
            delete_commit(approval, &group, &revisions)
        };
        self.library_show_delete(result)
    }

    fn library_show_delete(&mut self, result: Result<String, String>) -> bool {
        match result {
            Ok(message) => {
                self.library_changed();
                self.docs.confirm_toast(&message);
                true
            }
            Err(why) => {
                self.docs.fail_toast(&why);
                false
            }
        }
    }

    /// The picker answered: the note waiting for a place goes there.
    pub(super) fn library_move_to(&mut self, to: &Path, section: &[String]) {
        let Some(m) = self.ui.library.moving.take() else {
            return;
        };
        self.library_move(&m.file, m.line, &m.title, &m.note, to, section);
    }

    /// Moves the note written on `line` of `from` under the heading `section` of `to`. Within
    /// one file that is one write. Between two it is two: the new place first and the old one
    /// second, so that whatever goes wrong the note is in at least one of them; if the second
    /// cannot be made the toast says so, and the note is listed in both.
    pub(super) fn library_move(
        &mut self,
        from: &Path,
        line: usize,
        title: &str,
        note: &Path,
        to: &Path,
        section: &[String],
    ) -> bool {
        self.library_move_before(from, line, title, note, to, section, None)
    }

    /// [`App::library_move`] to a place in the manual sort: just above the note written on line
    /// `before` of `to` (the note takes that note's section), or with `None` at the end of
    /// `section`, as `library_move` does. The same checks and the same order of writes: within
    /// one file one write (`move_note_before`), between two the new place first
    /// (`add_note_before`) and the old line removed after.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn library_move_before(
        &mut self,
        from: &Path,
        line: usize,
        title: &str,
        note: &Path,
        to: &Path,
        section: &[String],
        before: Option<Before>,
    ) -> bool {
        if self.disk_busy() {
            return false;
        }
        let mut disk = ListingMove {
            dir: self.docs.library.dir.clone(),
            groups: [self.library_group_name(from), self.library_group_name(to)],
            files: [from.to_owned(), to.to_owned()],
            unsaved: self.undo_unsaved_paths(),
            notice: None,
            changed: false,
        };
        if self.split_runs_inline() || self.args.shot.is_some() {
            let moved = disk.commit(from, line, title, note, to, section, before);
            if disk.changed {
                self.library_changed();
            }
            self.listing_move_notice(disk.notice);
            return moved;
        }
        let from = from.to_owned();
        let to = to.to_owned();
        let note = note.to_owned();
        let title = title.to_owned();
        let section = section.to_vec();
        let before = before.map(|row| (row.line, row.note.to_owned(), row.section.to_vec()));
        let revision = self.library_read_revision;
        self.start_split_work(move || {
            let moved = disk.commit(
                &from,
                line,
                &title,
                &note,
                &to,
                &section,
                before.as_ref().map(|(line, note, section)| Before {
                    line: *line,
                    note,
                    section,
                }),
            );
            let read = disk
                .changed
                .then(|| crate::library_pane::read_library_for_commit(&disk.dir))
                .flatten();
            super::plan_write::SplitWork::ListingEdited(Box::new(move |app, present| {
                if disk.changed {
                    app.library_after_disk_change(read.filter(|_| present), revision);
                    app.workflow_refresh_tabs();
                }
                if moved && present {
                    app.ui.library.unfold_to(&to, &section);
                    app.library_build();
                    app.ui.library.follow(crate::library_pane::RowId::note(
                        crate::library_pane::key_of(&to, &section),
                        note,
                    ));
                }
                app.listing_move_notice(disk.notice);
                app.redraw();
            }))
        });
        false
    }

    fn listing_move_notice(&mut self, notice: Option<(String, bool)>) {
        if let Some((message, success)) = notice {
            if success {
                self.docs.confirm_toast(&message);
            } else {
                self.docs.fail_toast(&message);
            }
        }
    }

    /// "Find the file…": a picker, then the link's target is the file chosen. A note moved in
    /// the file manager is put right this way. The note the picker is for goes with its answer:
    /// off Windows the window stays live while a picker is open, and another "Find the file…"
    /// must not take this one's answer (audit 4, F12).
    pub(super) fn library_find_file(&mut self, file: &Path, line: usize, title: &str, note: &Path) {
        let target = Moving {
            file: file.to_path_buf(),
            line,
            title: title.to_string(),
            note: note.to_path_buf(),
        };
        #[cfg(windows)]
        {
            let start = note
                .parent()
                .filter(|p| p.is_dir())
                .map(Path::to_path_buf)
                .or_else(|| self.start_dir());
            let picked = platform::pick_files(start.as_deref()).into_iter().next();
            self.library_found(target, picked);
        }
        #[cfg(not(windows))]
        if !self.dialog_busy {
            self.dialog_busy = true;
            let wake = self.docs.waker();
            let start = note
                .parent()
                .filter(|p| p.is_dir())
                .map(Path::to_path_buf)
                .or_else(|| self.start_dir());
            platform::pick_files_async(start.as_deref(), move |files| {
                wake(Wake::Dialog(Picked::LibraryFile(target, files)));
            });
        }
    }

    /// The picker for "Find the file…" answered, for the note `m`.
    pub(super) fn library_found(&mut self, m: Moving, picked: Option<PathBuf>) {
        if let Some(path) = picked {
            self.library_set_note_path(&m.file, m.line, &m.note, &path);
        }
    }

    /// Writes `path` as the target of the link on `line`, keeping its title.
    pub(super) fn library_set_note_path(
        &mut self,
        file: &Path,
        line: usize,
        old: &Path,
        path: &Path,
    ) {
        let dir = self.docs.library.dir.clone();
        let link = crate::library_pane::link_path(file.parent().unwrap_or(Path::new("")), path);
        self.library_write(
            file,
            |t| {
                if !note_at(t, &dir, line, old) {
                    return None;
                }
                library::set_note_path(t, line, &link)
            },
            |b, a| {
                a.entries.len() == b.entries.len()
                    && a.entries
                        .iter()
                        .find(|e| e.line == line)
                        .is_some_and(|e| crate::library_pane::same_note(&e.path, path))
            },
        );
    }
}

pub(super) fn commit_order_on_disk(
    dir: &Path,
    read: &library::order::Order,
    order: &library::order::Order,
) -> (library::order::Order, Option<String>) {
    #[cfg(test)]
    between::run();
    let path = dir.join(library::order::FILE);
    let regular = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(std::io::Error::other("library.ini is not a regular file")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    };
    match regular.and_then(|()| coordinated(|| order.write_merged_coordinated(dir, read))) {
        Ok(written) => (written, None),
        Err(e) => (
            crate::library_pane::read_order(dir),
            Some(library_io_notice(e)),
        ),
    }
}

struct ListingMove {
    dir: PathBuf,
    groups: [String; 2],
    files: [PathBuf; 2],
    unsaved: Vec<PathBuf>,
    notice: Option<(String, bool)>,
    changed: bool,
}

impl ListingMove {
    fn failure(&mut self, message: &str) {
        self.notice = Some((message.into(), false));
    }

    fn success(&mut self, message: &str) {
        self.notice = Some((message.into(), true));
    }

    fn library_group_name(&self, path: &Path) -> String {
        self.groups[usize::from(path != self.files[0])].clone()
    }

    fn library_file_free(&self, file: &Path) -> Result<(), String> {
        if self
            .unsaved
            .iter()
            .any(|path| crate::recycle::same_file(path, file))
        {
            return Err(strings::library_unsaved(&file.display().to_string()));
        }
        Ok(())
    }

    fn library_write(
        &mut self,
        file: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
    ) -> bool {
        let dir = self.dir.clone();
        match self.library_attempt_checked(file, &dir, change, ok, || Ok(())) {
            Wrote::Done => true,
            Wrote::Nothing => false,
            Wrote::Refused(why) => {
                self.failure(&why);
                false
            }
        }
    }

    fn library_attempt_checked<G>(
        &mut self,
        file: &Path,
        dir: &Path,
        change: impl FnOnce(&str) -> Option<String>,
        ok: impl Fn(&Parsed, &Parsed) -> bool,
        check: impl FnOnce() -> Result<G, String>,
    ) -> Wrote {
        if let Err(why) = self.library_file_free(file) {
            return Wrote::Refused(why);
        }
        let result = library_attempt_on_disk(file, dir, change, ok, check);
        self.changed |= result == Wrote::Done;
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn commit(
        &mut self,
        from: &Path,
        line: usize,
        title: &str,
        note: &Path,
        to: &Path,
        section: &[String],
        before: Option<Before>,
    ) -> bool {
        let dir = self.dir.clone();
        // The place it goes is looked at before anything is written: the note the drop is
        // above must still be on its line, under its heading (review of #53, F2).
        if let Some(b) = before {
            let gone = match library_text(to) {
                Ok((text, _)) => (!b.holds(&text, &dir)).then(|| {
                    format!(
                        "the place in {} has changed since the pane read it",
                        self.library_group_name(to)
                    )
                }),
                Err(why) => Some(why),
            };
            if let Some(why) = gone {
                self.failure(&strings::library_failed(&why));
                return false;
            }
        }
        if from == to || crate::docs::same_file_identity(from, to).unwrap_or(false) {
            let done = self.library_write(
                from,
                |t| {
                    if !move_source_row(t, &dir, line, note)
                        .is_some_and(|(_, row)| row.title.is_empty() || row.title == title)
                    {
                        return None;
                    }
                    if let Some(b) = before {
                        if !b.holds(t, &dir) {
                            return None;
                        }
                        return library::move_note_before(t, line, b.line);
                    }
                    // The group's own row has no section heading: the line goes in the group's
                    // own notes rather than at the end of the file, under its last section.
                    if section.is_empty() {
                        library::move_note_in_group(t, line)
                    } else {
                        library::move_note(t, line, section)
                    }
                },
                |b, a| {
                    a.entries.len() == b.entries.len()
                        && a.entries.iter().any(|e| same_path(&e.path, note))
                },
            );
            if done {
                let group = self.library_group_name(to);
                self.success(&strings::library_moved(title, &group));
            }
            return done;
        }
        // Both files are checked before either is written, so a refusal leaves both alone.
        for file in [from, to] {
            if let Err(why) = self.library_file_free(file) {
                self.failure(&why);
                return false;
            }
        }
        let prepare = || {
            let (src, src_bom) = library_text(from)?;
            let (dst, dst_bom) = library_text(to)?;
            move_source_row(&src, &dir, line, note)
                .filter(|(_, row)| row.title.is_empty() || row.title == title)
                .ok_or_else(|| {
                    format!(
                        "the original listing in {} has changed since the pane read it",
                        self.library_group_name(from)
                    )
                })?;
            let src_after =
                library::remove_note(&src, line).ok_or("the original listing changed")?;
            let written = library::written_note(&src, line)
                .filter(|w| !whole_path(w))
                .map(|w| {
                    if w.starts_with('#') {
                        format!("- {w}")
                    } else {
                        w
                    }
                });
            let link = crate::library_pane::link_path(to.parent().unwrap_or(Path::new("")), note);
            let dst_after = match (before, written.as_deref()) {
                (Some(b), Some(w)) if b.holds(&dst, &dir) => {
                    library::add_written_before(&dst, b.line, w)
                }
                (Some(b), None) if b.holds(&dst, &dir) => {
                    library::add_note_before(&dst, b.line, title, &link)
                }
                (Some(_), _) => None,
                (None, Some(w)) => library::add_written_in_group(&dst, section, w),
                (None, None) => Some(library::add_note_in_group(&dst, section, title, &link)),
            }
            .ok_or("the destination listing changed")?;
            Ok::<_, String>((src, src_bom, src_after, dst, dst_bom, dst_after))
        };
        let (src, src_bom, src_after, dst, dst_bom, dst_after) = match prepare() {
            Ok(prepared) => prepared,
            Err(why) => {
                self.failure(&strings::library_failed(&why));
                return false;
            }
        };
        #[cfg(test)]
        between::run();
        let edit = || {
            library::move_listing(
                &dir,
                library::GroupEdit {
                    file: from,
                    before: &src,
                    after: &src_after,
                    bom: src_bom,
                },
                library::GroupEdit {
                    file: to,
                    before: &dst,
                    after: &dst_after,
                    bom: dst_bom,
                },
            )
        };
        let result = coordinated(|| match edit() {
            Err(e)
                if !e.destination_written && e.error.kind() == std::io::ErrorKind::WouldBlock =>
            {
                Err(e.error)
            }
            result => Ok(result),
        })
        .unwrap_or_else(|error| {
            Err(library::MoveListingError {
                destination_written: false,
                error,
            })
        });
        let there = self.library_group_name(to);
        match result {
            Ok(()) => {
                self.changed = true;
                self.success(&strings::library_moved(title, &there));
                true
            }
            Err(e) if e.destination_written => {
                self.changed = true;
                let here = self.library_group_name(from);
                self.failure(&strings::library_move_half(
                    title,
                    &there,
                    &here,
                    &e.to_string(),
                ));
                false
            }
            Err(e) => {
                let why = if e.error.kind() == std::io::ErrorKind::InvalidInput {
                    strings::library_failed("the groups would not read back as their notes")
                } else if e.error.kind() == std::io::ErrorKind::InvalidData {
                    let changed = |file: &Path, text: &str, bom| {
                        library_text(file)
                            .ok()
                            .as_ref()
                            .map(|(t, b)| (t.as_str(), *b))
                            != Some((text, bom))
                    };
                    if changed(from, &src, src_bom) {
                        strings::library_failed("the original listing changed")
                    } else if changed(to, &dst, dst_bom) {
                        strings::library_failed("the destination changed")
                    } else {
                        library_io_notice(e.error)
                    }
                } else {
                    library_io_notice(e.error)
                };
                self.failure(&why);
                false
            }
        }
    }
}

#[cfg(all(unix, test))]
mod unix_delete_tests {
    use super::*;

    #[test]
    fn a_replacement_after_verifying_the_handle_is_put_back() {
        let dir = super::super::files_tests::scratch("delete-unix-rename");
        let file = dir.join("Work.md");
        let original = dir.join("original");
        std::fs::write(&file, b"approved").unwrap();
        let approval = delete_revision(&file).unwrap();
        DELETE_BEFORE_RENAME.set(Some(|file, _saved| {
            std::fs::rename(file, file.with_file_name("original")).unwrap();
            std::fs::write(file, b"replacement").unwrap();
        }));
        assert!(matches!(
            delete_confirmed(approval, || true),
            Ok(Deleted::Changed)
        ));
        assert_eq!(std::fs::read(file).unwrap(), b"replacement");
        assert_eq!(std::fs::read(original).unwrap(), b"approved");
    }

    #[test]
    fn a_recovery_name_collision_never_replaces_the_file_that_arrived_first() {
        let dir = super::super::files_tests::scratch("delete-unix-collision");
        let group = dir.join("Work.md");
        std::fs::write(&group, b"approved").unwrap();
        let approval = delete_revision(&group).unwrap();
        let foreign = std::cell::RefCell::new(None);
        COLLISION.with(|cell| cell.set(None));
        DELETE_BEFORE_RENAME.set(Some(|_, saved| {
            std::fs::write(saved, b"foreign copy").unwrap();
            COLLISION.with(|cell| cell.set(Some(saved.to_owned())));
        }));
        let Deleted::Kept(saved) = delete_confirmed(approval, || true).unwrap() else {
            panic!("the approved file should be recoverable");
        };
        COLLISION.with(|cell| *foreign.borrow_mut() = cell.take());
        assert_eq!(
            std::fs::read(foreign.into_inner().unwrap()).unwrap(),
            b"foreign copy"
        );
        assert_eq!(std::fs::read(saved).unwrap(), b"approved");
    }

    thread_local! {
        static COLLISION: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
    }
}

#[cfg(test)]
mod delete_scan_tests {
    use super::*;

    #[test]
    fn a_lexically_owned_entry_still_needs_the_workers_disk_check() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = super::super::files_tests::app();
        a.session_path = Some(dir.path().join("settings.ini"));
        let folder = dir.path().join("library");
        std::fs::create_dir(&folder).unwrap();
        let missing = folder.join("gone.md");
        assert!(
            a.library_own_file(&missing),
            "the window only checks the name"
        );
        assert_eq!(
            delete_snapshot(&folder, &missing, &AtomicBool::new(false))
                .err()
                .as_deref(),
            Some(strings::LIBRARY_NOT_IN_FOLDER)
        );
    }

    #[test]
    fn an_alias_added_while_hashing_the_listing_prevents_disposition() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        std::fs::create_dir(&library).unwrap();
        let group = library.join("Work.md");
        let alias = dir.path().join("alias.md");
        std::fs::write(&group, "# Work\n").unwrap();
        let listing = format!(
            "# Other\n- [listed](<{}>)\n",
            alias.display().to_string().replace('\\', "/")
        );
        std::fs::write(library.join("Other.md"), listing).unwrap();
        let (approval, name, _, proof) =
            delete_snapshot(&library, &group, &AtomicBool::new(false)).unwrap();
        let (target, link) = (group.clone(), alias.clone());
        super::super::disk_scan::DURING_HASH.set(Some(Box::new(move || {
            #[cfg(windows)]
            std::fs::hard_link(target, link).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, link).unwrap();
        })));
        assert!(
            delete_commit(approval, &name, &proof)
                .unwrap_err()
                .contains("library changed")
        );
        assert!(group.exists() && alias.exists());
    }

    #[test]
    fn a_missing_external_listed_path_cannot_become_an_alias_during_delete() {
        let dir = super::super::files_tests::scratch("delete-missing-listed-alias");
        let library = dir.join("library");
        std::fs::create_dir(&library).unwrap();
        let group = library.join("Work.md");
        let alias = dir.join("listed-elsewhere.md");
        std::fs::write(&group, "# Work\n").unwrap();
        let other = format!(
            "# Other\n- [listed](<{}>)\n",
            alias.display().to_string().replace('\\', "/")
        );
        std::fs::write(library.join("Other.md"), other).unwrap();
        let (approval, name, _, proof) =
            delete_snapshot(&library, &group, &AtomicBool::new(false)).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&group, &alias).unwrap();
        #[cfg(windows)]
        std::fs::hard_link(&group, &alias).unwrap();
        assert!(
            delete_commit(approval, &name, &proof)
                .unwrap_err()
                .contains("library changed")
        );
        assert!(group.is_file() && alias.is_file());
    }

    #[test]
    fn a_listing_changed_since_the_worker_read_cannot_authorize_delete() {
        let dir = super::super::files_tests::scratch("delete-snapshot-changed");
        let library = dir.join("library");
        std::fs::create_dir(&library).unwrap();
        let group = library.join("Work.md");
        let other = library.join("Other.md");
        std::fs::write(&group, "# Work\n").unwrap();
        std::fs::write(&other, "# Other\n").unwrap();
        let mut a = super::super::library_write_tests::app_in(&dir);
        let worker_dir = library.clone();
        let worker_group = group.clone();
        let result = std::thread::spawn(move || {
            delete_snapshot(&worker_dir, &worker_group, &AtomicBool::new(false))
        })
        .join()
        .unwrap();
        assert!(result.is_ok());
        let approved = delete_revision(&group).unwrap();
        std::fs::write(&other, "# Other\n- [Work](Work.md)\n").unwrap();
        a.library_finish_delete(DeleteWork {
            origin: crate::app::disk_scan::WindowOrigin::of(
                &a,
                crate::app::disk_scan::ReadLane::DeletePrepare,
            ),
            dir: library,
            approved: Some(approved),
            result,
        });
        assert!(group.exists());
        assert!(
            a.docs
                .toast(Instant::now())
                .unwrap()
                .contains("library changed")
        );
    }
}

#[cfg(test)]
#[test]
fn r13_stale_delete_delivers_the_real_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::library_write_tests::app_in(dir.path());
    use super::disk_scan::{ReadLane, WindowOrigin};
    let origin = Box::new(WindowOrigin::of(&app, ReadLane::WorkflowWrite));
    app.delete_busy = true;
    app.delete_job = Some(
        app.delete_worker
            .start(
                "check-delete-result",
                || {},
                move |_| {
                    DeleteResult::Committed(
                        Box::new(Err("The approved file changed. It was kept.".into())),
                        0,
                        origin,
                    )
                },
            )
            .unwrap(),
    );
    app.docs.go_to_or_wait(1, 1);
    app.docs.navigation_revision = app.docs.navigation_revision.wrapping_add(1);
    let until = Instant::now() + Duration::from_secs(5);
    while app.delete_busy {
        assert!(Instant::now() < until);
        app.library_take_delete();
        std::thread::yield_now();
    }
    assert_eq!(
        app.docs.toast_line().unwrap().text,
        "The approved file changed. It was kept."
    );
}

#[cfg(test)]
#[test]
fn r13_delete_refusal_refreshes_the_cache_when_recovery_may_have_changed_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = super::library_write_tests::app_in(dir.path());
    let revision = app.library_read_revision;
    let origin = Box::new(disk_scan::WindowOrigin::of(
        &app,
        disk_scan::ReadLane::WorkflowWrite,
    ));
    app.delete_busy = true;
    app.library_accept_delete(DeleteResult::Committed(
        Box::new(Err("It was kept in the recovery folder.".into())),
        revision,
        origin,
    ));
    assert!(!app.delete_busy);
    assert_ne!(app.library_read_revision, revision);
}
