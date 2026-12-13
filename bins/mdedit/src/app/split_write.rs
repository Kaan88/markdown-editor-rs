//! App-side Split writer for the pinned toolkit, whose read-back opens by pathname
//! without bounds. It uses the same signed run record and library gate as toolkit Split.

use crate::library_pane::read_regular_own_path;
use mdedit_core::runs::{
    self, Failure, Gate, Kind, Link, NoteRec, Original, Record, Report, Request, State,
};
use mdshared_app::{paths::comparable, update::sha256_hex};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

pub(super) fn verify(path: &Path, expected: &str) -> Result<(), String> {
    let bytes = read_regular_own_path(path, expected.len()).map_err(|e| e.to_string())?;
    if bytes == expected.as_bytes() {
        Ok(())
    } else {
        Err("does not read back the same".into())
    }
}

const RECORD_MAX: usize = 4 * 1024 * 1024;
const CREATED: &str = "mdedit split identity v1 ";

/// The pinned checkpoint method locks and reopens the record internally. Stage its signed
/// representation via the public API and publish it while holding the original run lock.
fn guard(path: &Path, library: &Path) -> io::Result<std::fs::File> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("the run record has no name"))?;
    let dir = library.join(".run-locks");
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("the run lock directory changed"));
    }
    let mut options = std::fs::File::options();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let lock = options.open(dir.join(name).with_extension("lock"))?;
    let meta = lock.metadata()?;
    if !meta.is_file() || meta.is_symlink() {
        return Err(io::Error::other("the run lock is not a regular file"));
    }
    lock.try_lock()?;
    Ok(lock)
}

pub(super) fn record_bytes(path: &Path) -> io::Result<(crate::docs::FileIdentity, Vec<u8>)> {
    let (file, meta) = crate::library_pane::open_regular_own(path)?;
    let identity = crate::docs::file_identity(&file)?;
    let bytes = crate::library_pane::read_open_regular(&file, &meta, RECORD_MAX)?;
    Ok((identity, bytes))
}

fn same_record(bytes: &[u8], library: &Path, expected: &Record) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| Record::from_json(text, library))
        .is_some_and(|now| now == *expected || now.to_json(library) == expected.to_json(library))
}

// A staging directory is never armed for recursive cleanup. If an operation
// cannot prove ownership, its error names the directory left for inspection.
fn staging(parent: &Path, prefix: &str) -> io::Result<PathBuf> {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(parent)
        .map(tempfile::TempDir::keep)
}

fn kept(stage: &Path, error: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!(
        "{error}. The staging folder was kept at {}",
        stage.display()
    ))
}

fn keep_mode(path: &Path) -> io::Result<std::fs::Permissions> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err(io::Error::other(format!(
            "{} is read-only or not a regular file",
            path.display()
        )));
    }
    Ok(meta.permissions())
}

pub(super) fn directory_identity(path: &Path) -> io::Result<crate::docs::FileIdentity> {
    let mut open = std::fs::File::options();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        open.access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = open.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(io::Error::other("the directory entry changed"));
    }
    crate::docs::file_identity(&file)
}

pub(super) fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(test)]
    SYNC_DIRECTORY.with(|hook| {
        if let Some(check) = hook.borrow().as_ref() {
            check(path);
        }
    });
    #[cfg(test)]
    if SYNC_DIRECTORY_ERROR.with(|hook| hook.borrow().as_deref() == Some(path)) {
        return Err(io::Error::other("test directory sync failure"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?
            .sync_all()?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_DATA,
        };
        let file = std::fs::File::options()
            .write(true)
            .access_mode(FILE_WRITE_DATA)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = file.metadata()?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(io::Error::other("the directory entry changed"));
        }
        file.sync_all()?;
    }
    Ok(())
}

struct Checkpoint<'a> {
    path: &'a Path,
    library: &'a Path,
    current: (crate::docs::FileIdentity, Vec<u8>),
    _lock: std::fs::File,
}

impl<'a> Checkpoint<'a> {
    fn open(path: &'a Path, library: &'a Path, initial: &Record) -> io::Result<Self> {
        let lock = guard(path, library)?;
        let current = record_bytes(path)?;
        keep_mode(path)?;
        if !same_record(&current.1, library, initial) {
            return Err(io::Error::other("the run record changed"));
        }
        Ok(Self {
            path,
            library,
            current,
            _lock: lock,
        })
    }

    fn save(&mut self, record: &Record) -> io::Result<()> {
        let parent = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("the record has no folder"))?;
        let mode = keep_mode(self.path)?;
        let stage = staging(parent, ".mdedit-split-run-")?;
        self.publish(record, parent, &stage, mode)
            .map_err(|e| kept(&stage, e))
    }

    fn publish(
        &mut self,
        record: &Record,
        parent: &Path,
        stage: &Path,
        mode: std::fs::Permissions,
    ) -> io::Result<()> {
        let draft = record.create(stage)?;
        let name = draft
            .file_name()
            .ok_or_else(|| io::Error::other("the draft has no name"))?;
        let lock_path = stage.join(".run-locks").join(name).with_extension("lock");
        let lock = crate::library_pane::open_regular_own(&lock_path)?.0;
        let lock_id = crate::docs::file_identity(&lock)?;
        drop(lock);
        // The pinned public close API signs against the supplied library root. Only the
        // private draft is handed to it, so relative paths survive moving the library.
        let (_, revision) = runs::load_with_revision(&draft, self.library)
            .ok_or_else(|| io::Error::other("the draft run could not be read"))?;
        record.close_if_revision(&draft, self.library, &revision)?;
        #[cfg(unix)]
        {
            let (file, _) = crate::library_pane::open_regular_own(&draft)?;
            file.set_permissions(mode.clone())?;
            file.sync_all()?;
        }
        let next = record_bytes(&draft)?;
        if !same_record(&next.1, self.library, record) {
            return Err(io::Error::other(
                "the run checkpoint could not be read back",
            ));
        }
        #[cfg(test)]
        BEFORE_CHECKPOINT.with(|hook| {
            if let Some(hook) = hook.take() {
                hook(self.path);
            }
        });
        let entry_is = |path: &Path, test: fn(&std::fs::Metadata) -> bool| {
            path.symlink_metadata().as_ref().is_ok_and(test)
        };
        if !record_bytes(&draft).is_ok_and(|current| current == next)
            || !record_bytes(self.path).is_ok_and(|current| current == self.current)
            || !entry_is(parent, std::fs::Metadata::is_dir)
            || !entry_is(stage, std::fs::Metadata::is_dir)
            || !entry_is(&stage.join(runs::RUNS_DIR), std::fs::Metadata::is_dir)
            || !entry_is(&draft, std::fs::Metadata::is_file)
            || keep_mode(self.path).ok() != Some(mode)
        {
            return Err(io::Error::other(format!(
                "the run record changed. It was kept at {}",
                self.path.display()
            )));
        }
        // Rename the checked directory entry without following its final component.
        std::fs::rename(&draft, self.path)?;
        self.current = next;
        sync_dir(parent)?;
        if !crate::library_pane::open_regular_own(&lock_path)
            .and_then(|(file, _)| crate::docs::file_identity(&file))
            .is_ok_and(|id| id == lock_id)
        {
            return Err(io::Error::other("the draft lock changed"));
        }
        std::fs::remove_file(&lock_path)?;
        std::fs::remove_dir(stage.join(".run-locks"))?;
        std::fs::remove_dir(stage.join(runs::RUNS_DIR))?;
        std::fs::remove_dir(stage)?;
        Ok(())
    }
}

fn creation_identity(file: &std::fs::File) -> io::Result<String> {
    let id = crate::docs::file_identity(file)?;
    // Birth time rules out a newly allocated file reusing a deleted file's inode.
    let birth = file.metadata()?.created().ok();
    Ok(format!("{CREATED}{id:?} {birth:?}"))
}

struct Draft {
    stage: PathBuf,
    path: PathBuf,
    receipt: Original,
}

fn stage_note(note: &runs::NewNote, digest: &str, roots: &[PathBuf]) -> io::Result<Option<Draft>> {
    let parent = approved_parent(&note.path, roots)?;
    if note.already || note.path.symlink_metadata().is_ok() {
        return Ok(None);
    }
    let stage = staging(&parent, ".mdedit-split-")?;
    let path = stage.join("note");
    let mut file = std::fs::File::create_new(&path).map_err(|e| kept(&stage, e))?;
    file.write_all(note.text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| kept(&stage, e))?;
    let receipt = Original {
        path: note.path.clone(),
        sha256: digest.into(),
        written: String::new(),
        len: note.text.len() as u64,
        bom: false,
        text: creation_identity(&file).map_err(|e| kept(&stage, e))?,
    };
    Ok(Some(Draft {
        stage,
        path,
        receipt,
    }))
}

fn approved_parent(path: &Path, roots: &[PathBuf]) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("the note has no folder"))?;
    let parent = parent.canonicalize()?;
    let plain = if cfg!(windows) {
        mdshared_app::paths::canonical_or_absolute(&parent)
    } else {
        parent.clone()
    };
    if roots.iter().any(|root| plain.starts_with(root)) {
        Ok(parent)
    } else {
        Err(io::Error::other(format!(
            "{} resolves outside the approved folders",
            path.display()
        )))
    }
}

/// Save the identity of every draft in the batch before any of them becomes visible.
fn publish_batch<'a>(
    notes: &'a [runs::NewNote],
    start: usize,
    record: &mut Record,
    checkpoint: &mut Checkpoint<'_>,
    report: &mut Report,
    written: &mut Vec<&'a runs::NewNote>,
    roots: &[PathBuf],
) -> io::Result<()> {
    let mut staged = Vec::new();
    for (i, note) in notes.iter().enumerate() {
        let index = start + i;
        match stage_note(note, &record.notes[index].sha256, roots) {
            Ok(Some(draft)) => {
                record.notes[index].created = true;
                record.originals.push(draft.receipt.clone());
                staged.push((index, note, draft));
            }
            Ok(None) => existing_note(note, report, written),
            Err(e) => report.note_failures.push(Failure {
                path: note.path.clone(),
                why: e.to_string(),
            }),
        }
    }
    if staged.is_empty() {
        return Ok(());
    }
    if let Err(error) = checkpoint.save(record) {
        for (_, note, draft) in staged {
            let clean = || -> io::Result<()> {
                if draft.stage.canonicalize()? != draft.stage {
                    return Err(io::Error::other("the staging folder changed"));
                }
                let (file, _) = crate::library_pane::open_regular_own(&draft.path)?;
                verify_owned(&file, &draft.receipt).map_err(io::Error::other)?;
                drop(file);
                if draft.stage.canonicalize()? != draft.stage {
                    return Err(io::Error::other("the staging folder changed"));
                }
                let (current, _) = crate::library_pane::open_regular_own(&draft.path)?;
                if creation_identity(&current)? != draft.receipt.text {
                    return Err(io::Error::other("the draft changed"));
                }
                drop(current);
                std::fs::remove_file(&draft.path)?;
                std::fs::remove_dir(&draft.stage)
            };
            if let Err(e) = clean() {
                report.note_failures.push(Failure {
                    path: note.path.clone(),
                    why: kept(&draft.stage, e).to_string(),
                });
            }
        }
        return Err(error);
    }
    let mut synced = std::collections::HashSet::new();
    let mut unmade = Vec::new();
    for (index, note, draft) in staged {
        let publish = || {
            let (file, _) = crate::library_pane::open_regular_own(&draft.path)?;
            if creation_identity(&file)? != draft.receipt.text
                || draft.stage.canonicalize()? != draft.stage
                || draft.stage.parent() != Some(approved_parent(&note.path, roots)?.as_path())
            {
                return Err(io::Error::other("the note or staging folder changed"));
            }
            drop(file);
            crate::docs::move_no_replace(&draft.path, &note.path)?;
            Ok::<_, io::Error>(())
        };
        match publish() {
            Ok(()) => {
                if let Some(parent) = draft.stage.parent() {
                    synced.insert(parent.to_owned());
                }
                report.notes_written.push(note.path.clone());
                written.push(note);
                if let Err(e) = std::fs::remove_dir(&draft.stage) {
                    report.note_failures.push(Failure {
                        path: note.path.clone(),
                        why: kept(&draft.stage, e).to_string(),
                    });
                }
                #[cfg(test)]
                AFTER_PUBLISH.with(|hook| {
                    if let Some(hook) = hook.take() {
                        hook(checkpoint.path);
                    }
                });
            }
            Err(e) => {
                record.notes[index].created = false;
                unmade.push(&note.path);
                report.note_failures.push(Failure {
                    path: note.path.clone(),
                    why: kept(&draft.stage, e).to_string(),
                });
            }
        }
    }
    record
        .originals
        .retain(|receipt| !unmade.contains(&&receipt.path));
    for dir in synced {
        sync_dir(&dir)
            .map_err(|e| io::Error::other(format!("Could not sync {}: {e}", dir.display())))?;
    }
    Ok(())
}

fn existing_note<'a>(
    note: &'a runs::NewNote,
    report: &mut Report,
    written: &mut Vec<&'a runs::NewNote>,
) {
    match verify(&note.path, &note.text) {
        Ok(()) => {
            report.notes_present.push(note.path.clone());
            written.push(note);
        }
        Err(why) => report.note_failures.push(Failure {
            path: note.path.clone(),
            why,
        }),
    }
}

/// The pinned Undo checks the digest. For a Split that saved receipts it must also check the
/// created descriptor, including when disposal uses the system's recoverable bin.
pub(super) struct OwnedNotes<'a, B> {
    pub record: &'a Record,
    pub bin: B,
}

impl<B: runs::Bin> OwnedNotes<'_, B> {
    fn note_receipt(&self, path: &Path) -> Result<Option<&Original>, String> {
        if self.record.kind != Kind::Split
            || !self
                .record
                .notes
                .iter()
                .any(|n| n.created && n.path == path)
        {
            return Ok(None);
        }
        self.record
            .originals
            .iter()
            .find(|o| o.path == path && o.text.starts_with(CREATED))
            .map(Some)
            .ok_or_else(|| "the split has no creation receipt for this note".into())
    }
}

fn verify_owned(file: &std::fs::File, receipt: &Original) -> Result<(), String> {
    let check = || -> io::Result<bool> {
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.file_type().is_symlink()
            || creation_identity(file)? != receipt.text
        {
            return Ok(false);
        }
        let max =
            usize::try_from(receipt.len.min(runs::DIGEST_MAX_BYTES)).map_err(io::Error::other)?;
        let bytes = crate::library_pane::read_open_regular(file, &meta, max)?;
        Ok(bytes.len() as u64 == receipt.len && sha256_hex(&bytes) == receipt.sha256)
    };
    if check().unwrap_or(false) {
        Ok(())
    } else {
        Err("the file is not the note this Split created".into())
    }
}

#[cfg(windows)]
fn delete_owned(path: &Path, receipt: &Original) -> Result<(), String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::GENERIC_READ,
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FileDispositionInfo, SetFileInformationByHandle,
        },
    };
    let file = std::fs::File::options()
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| e.to_string())?;
    verify_owned(&file, receipt)?;
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the handle that proved the identity and the disposition live through the call.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            size_of_val(&disposition) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().to_string());
    }
    Ok(())
}

/// Stage a pathname-based disposal exclusively and verify the object that actually moved.
fn dispose_staged(
    path: &Path,
    receipt: &Original,
    dispose: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let parent = path.parent().ok_or("the note has no folder")?;
    let name = path.file_name().ok_or("the note has no name")?;
    let folder = staging(parent, ".mdedit-split-undo-").map_err(|e| e.to_string())?;
    let saved = folder.join(name);
    #[cfg(test)]
    BEFORE_DISPOSE_MOVE.with(|hook| {
        if let Some(hook) = hook.take() {
            hook(&saved);
        }
    });
    #[cfg(test)]
    BEFORE_DISPOSE.with(|hook| {
        if let Some(hook) = hook.take() {
            hook(path);
        }
    });
    crate::docs::move_no_replace(path, &saved).map_err(|e| kept(&folder, e).to_string())?;
    let result = crate::library_pane::open_regular_own(&saved)
        .map_err(|e| e.to_string())
        .and_then(|(file, _)| verify_owned(&file, receipt))
        .and_then(|()| dispose(&saved));
    if let Err(why) = result {
        if let Err(restore) = crate::docs::move_no_replace(&saved, path) {
            return Err(format!(
                "{why}. It was kept at {} ({restore}).",
                saved.display()
            ));
        }
        let _ = std::fs::remove_dir(folder);
        return Err(why);
    }
    Ok(())
}

impl<B: runs::Bin> runs::Bin for OwnedNotes<'_, B> {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        let Some(receipt) = self.note_receipt(path)? else {
            return self.bin.recycle(path);
        };
        let receipt = receipt.clone();
        self.bin.may_write(path)?;
        if self.bin.removes_for_good_at(path) || self.bin.removes_for_good() {
            if runs::standing(self.record) != runs::Standing::Signed {
                return Err(
                    "the run's ownership could not be authenticated for permanent removal".into(),
                );
            }
            #[cfg(windows)]
            return delete_owned(path, &receipt);
            #[cfg(unix)]
            return dispose_staged(path, &receipt, |saved| {
                std::fs::remove_file(saved).map_err(|e| e.to_string())?;
                if let Some(parent) = saved.parent() {
                    let _ = std::fs::remove_dir(parent);
                }
                Ok(())
            });
        }
        dispose_staged(path, &receipt, |saved| self.bin.recycle(saved))
    }

    fn may_remove(&mut self, path: &Path) -> Result<(), String> {
        if self.note_receipt(path)?.is_some() {
            return Err("the split needs an identity-checked disposal for this note".into());
        }
        self.bin.may_remove(path)
    }

    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        self.bin.may_write(path)
    }

    fn recoverable(&self) -> bool {
        self.bin.recoverable()
    }

    fn removes_for_good(&self) -> bool {
        self.record.kind != Kind::Split && self.bin.removes_for_good()
    }

    fn removes_for_good_at(&self, path: &Path) -> bool {
        self.note_receipt(path)
            .is_ok_and(|receipt| receipt.is_none())
            && (self.bin.removes_for_good_at(path) || self.bin.removes_for_good())
    }
}

pub(super) fn write(
    req: &Request,
    source: &crate::plan_ui::Source,
    group_created: bool,
    gate: &mut dyn Gate,
    openable: &mut Vec<VerifiedNote>,
) -> Report {
    let mut report = Report::default();
    let root = comparable(&req.library);
    let home = comparable(&req.group.home);
    let roots = [
        mdshared_app::paths::canonical_or_absolute(&req.library),
        mdshared_app::paths::canonical_or_absolute(&req.group.home),
    ];
    let inside = |p: &Path| {
        !p.components().any(|c| c == Component::ParentDir) && {
            let p = comparable(p);
            p.starts_with(&root) || p.starts_with(&home)
        }
    };
    if let Some(path) = req
        .folders
        .iter()
        .chain(req.notes.iter().map(|n| &n.path))
        .find(|p| !inside(p))
    {
        report.start_error = Some(format!(
            "The run could not start: {} is outside the library and the group's folder.",
            path.display()
        ));
        return report;
    }
    let (started_secs, started) = runs::now_utc();
    let disk_source = read_regular_own_path(
        &req.source,
        usize::try_from(source.len).unwrap_or(usize::MAX),
    );
    if !disk_source.is_ok_and(|bytes| sha256_hex(&bytes) == source.sha256) {
        report.start_error = Some("The source file changed. Open the split plan again.".into());
        return report;
    }
    let mut record = Record {
        version: runs::RECORD_VERSION,
        kind: Kind::Split,
        started,
        started_secs,
        state: State::Writing,
        instruction: req.instruction.clone(),
        sent: req.sent.clone(),
        source: runs::Source {
            path: req.source.clone(),
            len: source.len,
            sha256: source.sha256.clone(),
            recycled: false,
        },
        group: runs::Group {
            created: group_created,
            ..req.group.clone()
        },
        folders: Vec::new(),
        notes: req
            .notes
            .iter()
            .map(|n| NoteRec {
                path: n.path.clone(),
                created: false,
                sha256: sha256_hex(n.text.as_bytes()),
                ranges: n.ranges.clone(),
                heading_shift: n.heading_shift,
                title_added: n.title_added,
                sections: n.sections.clone(),
                line: Link::new(n).line,
            })
            .collect(),
        pictures: Vec::new(),
        sections_added: Vec::new(),
        moved: None,
        originals: Vec::new(),
        added: Vec::new(),
        copied: Vec::new(),
        removed: Vec::new(),
    };
    let path = match record.create(&req.library) {
        Ok(path) => path,
        Err(e) => {
            report.start_error = Some(format!("The run could not start: {e}"));
            return report;
        }
    };
    report.record_path = Some(path.clone());
    let mut checkpoint = match Checkpoint::open(&path, &req.library, &record) {
        Ok(checkpoint) => checkpoint,
        Err(e) => {
            report.start_error = Some(format!("The run could not start: {e}"));
            return report;
        }
    };

    let home_current = || {
        let (text, _) = super::library_write::library_text(&req.group.file)?;
        let parsed = mdshared_app::library::parse(&text, &req.library);
        super::plan_write::check_split_home(&req.group, &req.library, &parsed)
    };
    if let Err(why) = home_current() {
        report.close_error = Some(why);
        report.record = Some(record);
        return report;
    }

    for folder in &req.folders {
        let mut missing = Vec::new();
        for dir in folder
            .ancestors()
            .take_while(|d| inside(d) && d.symlink_metadata().is_err())
        {
            missing.push(dir.to_owned());
        }
        let made = missing.into_iter().rev().try_for_each(|dir| {
            let real = mdshared_app::paths::canonical_or_absolute(&dir);
            if !roots.contains(&real) {
                approved_parent(&dir, &roots)?;
            }
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    record.folders.push(dir);
                    Ok(())
                }
                Err(e)
                    if e.kind() == io::ErrorKind::AlreadyExists
                        && dir.symlink_metadata().is_ok_and(|m| m.is_dir()) =>
                {
                    Ok(())
                }
                Err(e) => Err(e),
            }
        });
        if let Err(e) = made {
            report.folder_failures.push(Failure {
                path: folder.clone(),
                why: e.to_string(),
            });
        }
    }
    let mut dirs = std::collections::HashSet::new();
    for dir in &record.folders {
        dirs.insert(dir.as_path());
        dirs.extend(dir.parent());
    }
    let mut dirs: Vec<_> = dirs.into_iter().collect();
    dirs.sort_by_key(|dir| std::cmp::Reverse(dir.components().count()));
    for dir in dirs {
        if let Err(e) = dir.canonicalize().and_then(|path| sync_dir(&path)) {
            report.folder_failures.push(Failure {
                path: dir.to_owned(),
                why: format!("Could not sync the new folder: {e}"),
            });
        }
    }
    if let Err(e) = checkpoint.save(&record) {
        report.close_error = Some(e.to_string());
        report.record = Some(record);
        return report;
    }
    if !report.folder_failures.is_empty() {
        report.record = Some(record);
        return report;
    }
    let mut written = Vec::new();
    let first = req.notes.len().min(1);
    let batches = std::iter::once(&req.notes[..first]).chain(req.notes[first..].chunks(128));
    let mut start = 0;
    for batch in batches {
        if let Err(why) = home_current() {
            report.close_error = Some(why);
            report.record = Some(record);
            return report;
        }
        if let Err(e) = publish_batch(
            batch,
            start,
            &mut record,
            &mut checkpoint,
            &mut report,
            &mut written,
            &roots,
        ) {
            report.close_error = Some(e.to_string());
            report.record = Some(record);
            return report;
        }
        start += batch.len();
    }
    #[cfg(test)]
    BEFORE_VERIFY.with(|hook| {
        if let Some(hook) = hook.take() {
            hook();
        }
    });
    let candidates: std::collections::HashSet<_> = written.iter().map(|n| &n.path).collect();
    let mut links = Vec::new();
    for note in req
        .notes
        .iter()
        .filter(|note| candidates.contains(&note.path))
    {
        let receipt = record
            .originals
            .iter()
            .find(|receipt| receipt.path == note.path);
        let verified = approved_parent(&note.path, &roots)
            .map_err(|e| e.to_string())
            .and_then(|_| VerifiedNote::read_back(note, receipt));
        match verified {
            Err(why) => {
                let failure = |why| Failure {
                    path: note.path.clone(),
                    why,
                };
                report.check_failures.push(failure(why));
                report.notes_written.retain(|path| path != &note.path);
                report.notes_present.retain(|path| path != &note.path);
            }
            Ok(verified) => {
                openable.push(verified);
                links.push(Link::new(note));
            }
        }
    }
    if let Err(e) = checkpoint.save(&record) {
        report.close_error = Some(e.to_string());
        report.record = Some(record);
        return report;
    }
    if !links.is_empty() {
        match gate.add_links_read(&req.group.file, &links) {
            Ok(Some(read)) => {
                let before = mdshared_app::library::parse(&read.before, &req.library);
                let after = mdshared_app::library::parse(&read.after, &req.library);
                record.sections_added = after
                    .sections
                    .into_iter()
                    .filter(|s| {
                        !before.sections.contains(s)
                            && links.iter().any(|link| link.sections.starts_with(s))
                    })
                    .collect();
                let receipt = runs::Added {
                    file: req.group.file.clone(),
                    before: read.before,
                    written: sha256_hex(read.after.as_bytes()),
                };
                record.added.push(receipt);
                if !super::notes_write::record_fits(record.to_json(&req.library).len(), &record) {
                    record.added.clear();
                }
                report.linked.push(req.group.file.clone());
            }
            Ok(None) => report.linked.push(req.group.file.clone()),
            Err(why) => report.link_failures.push(Failure {
                path: req.group.file.clone(),
                why,
            }),
        }
    }
    record.state = if report.link_failures.is_empty() {
        State::Done
    } else {
        State::LinksPending
    };
    let saved = checkpoint.save(&record);
    drop(checkpoint);
    match saved {
        Ok(()) => {
            report.closed = true;
            runs::prune(&req.library, started_secs);
        }
        Err(e) => report.close_error = Some(e.to_string()),
    }
    report.record = Some(record);
    report
}

/// Evidence from the handle that passed Split's final read-back.
pub(super) struct VerifiedNote {
    pub(super) path: PathBuf,
    identity: String,
    digest: String,
    len: usize,
}

impl VerifiedNote {
    fn read_back(note: &runs::NewNote, receipt: Option<&Original>) -> Result<Self, String> {
        let (file, meta) =
            crate::library_pane::open_regular_own(&note.path).map_err(|e| e.to_string())?;
        let identity = creation_identity(&file).map_err(|e| e.to_string())?;
        if receipt.is_some_and(|receipt| receipt.text != identity) {
            return Err("the published file's identity changed".into());
        }
        let len = note.from_source.len();
        let bytes =
            crate::library_pane::read_open_regular(&file, &meta, len).map_err(|e| e.to_string())?;
        if bytes != note.from_source.as_bytes() {
            return Err("does not read back the same".into());
        }
        Ok(Self {
            path: note.path.clone(),
            identity,
            digest: sha256_hex(&bytes),
            len,
        })
    }

    pub(super) fn load(
        &self,
        opts: &mdedit_core::load::LoadOptions,
    ) -> Result<(PathBuf, mdedit_core::load::Loaded), String> {
        let load = || -> Result<_, String> {
            if self.len as u64 > opts.max_bytes {
                return Err("the note exceeds the editor's file size limit".into());
            }
            let path = mdshared_app::paths::canonical_or_absolute(&self.path);
            let (file, meta) =
                crate::library_pane::open_regular_own(&self.path).map_err(|e| e.to_string())?;
            if creation_identity(&file).map_err(|e| e.to_string())? != self.identity {
                return Err("its file identity changed after Split verified it".into());
            }
            let bytes = crate::library_pane::read_open_regular(&file, &meta, self.len)
                .map_err(|e| e.to_string())?;
            if bytes.len() != self.len || sha256_hex(&bytes) != self.digest {
                return Err("its contents changed after Split verified it".into());
            }
            if mdshared_app::paths::canonical_or_absolute(&self.path) != path {
                return Err("its location changed after Split verified it".into());
            }
            let mut loaded = mdedit_core::load::load_bytes(&bytes, opts);
            loaded.info.stamp = mdshared_app::files::FileStamp::Present {
                modified: meta.modified().ok(),
                size: meta.len(),
            };
            Ok((path, loaded))
        };
        load().map_err(|why| {
            format!(
                "Split skipped opening {} because {why}.",
                self.path.display()
            )
        })
    }
}

/// Recheck every output and its listing after publication, immediately before handing the
/// verified source to the bin. The pinned recycle path appends to a pathname-based activity log.
pub(super) fn recycle_source(
    report: &mut Report,
    req: &Request,
    bin: &mut dyn crate::recycle::RecycleBin,
    openable: &mut Vec<VerifiedNote>,
) -> Result<(), String> {
    if !report.closed
        || !report.note_failures.is_empty()
        || !report.check_failures.is_empty()
        || !report.folder_failures.is_empty()
        || !report.link_failures.is_empty()
        || report.group_failure.is_some()
        || report.notes_written.len() + report.notes_present.len() != req.notes.len()
        || req.notes.is_empty()
        || !report.linked.contains(&req.group.file)
    {
        return Err("not every note was written, read back and listed".into());
    }
    let (Some(record), Some(path)) = (&mut report.record, &report.record_path) else {
        return Err("the run did not start".into());
    };
    if record.state != State::Done || record.source.path != req.source {
        return Err("the run's record is not closed as done".into());
    }
    if let Some(why) = bin.refusal(&req.source) {
        return Err(super::plan_write::lower_first(&why));
    }
    let mut checkpoint = Checkpoint::open(path, &req.library, record).map_err(|e| e.to_string())?;
    let mut revisions = super::disk_scan::Revisions::default();
    revisions.watch(&req.source).map_err(|e| e.to_string())?;
    revisions
        .watch_target(&req.source)
        .map_err(|e| e.to_string())?;
    let (source, meta) =
        crate::library_pane::open_regular_own(&req.source).map_err(|e| e.to_string())?;
    let source_id = crate::docs::file_identity(&source).map_err(|e| e.to_string())?;
    let size = usize::try_from(record.source.len).map_err(|e| e.to_string())?;
    let bytes =
        crate::library_pane::read_open_regular(&source, &meta, size).map_err(|e| e.to_string())?;
    if bytes.len() != size || sha256_hex(&bytes) != record.source.sha256 {
        return Err("the source changed since the notes were cut from it".into());
    }
    drop(source);
    let mut output_failure = None;
    for note in &req.notes {
        let checked = (|| -> Result<(), String> {
            revisions.watch(&note.path).map_err(|e| e.to_string())?;
            revisions
                .watch_target(&note.path)
                .map_err(|e| e.to_string())?;
            let (file, meta) =
                crate::library_pane::open_regular_own(&note.path).map_err(|e| e.to_string())?;
            if crate::docs::file_identity(&file).map_err(|e| e.to_string())? == source_id {
                return Err("this note is also the source file".into());
            }
            if let Some(receipt) = record
                .originals
                .iter()
                .find(|receipt| receipt.path == note.path && receipt.text.starts_with(CREATED))
            {
                verify_owned(&file, receipt)?;
            } else {
                let bytes = crate::library_pane::read_open_regular(&file, &meta, note.text.len())
                    .map_err(|e| e.to_string())?;
                if bytes != note.text.as_bytes() {
                    return Err("does not read back the same".into());
                }
            }
            Ok(())
        })();
        if let Err(why) = checked {
            openable.retain(|verified| verified.path != note.path);
            output_failure.get_or_insert_with(|| format!("{}: {why}", note.path.display()));
        }
    }
    if let Some(why) = output_failure {
        return Err(why);
    }
    revisions
        .watch(&req.group.file)
        .map_err(|e| e.to_string())?;
    revisions
        .watch_target(&req.group.file)
        .map_err(|e| e.to_string())?;
    let bytes = read_regular_own_path(&req.group.file, mdshared_app::library::MAX_FILE_BYTES)
        .map_err(|e| format!("{} changed: {e}", req.group.file.display()))?;
    let (text, invalid) = mdshared_app::files::decode(&bytes);
    if invalid || text.contains('\0') {
        return Err(format!(
            "{} contains unreadable text",
            req.group.file.display()
        ));
    }
    let parsed = mdshared_app::library::parse(&text, &req.library);
    super::plan_write::check_split_home(&req.group, &req.library, &parsed)?;
    if !req.notes.iter().all(|note| {
        parsed.entries.iter().any(|entry| {
            mdshared_app::paths::same_path(&entry.path, &note.path)
                && entry.sections == note.sections
        })
    }) {
        return Err(format!(
            "{} no longer lists every note",
            req.group.file.display()
        ));
    }
    if record
        .added
        .iter()
        .any(|entry| entry.file == req.group.file && entry.written != sha256_hex(text.as_bytes()))
    {
        return Err(format!(
            "{} changed after the notes were listed",
            req.group.file.display()
        ));
    }
    if !revisions.current() {
        openable.clear();
        return Err("the notes or their listing changed before recycling".into());
    }
    // Source bytes were checked on the same handle that supplied the identity.
    // Check them once more after the output and listing reads.
    let (source, meta) =
        crate::library_pane::open_regular_own(&req.source).map_err(|e| e.to_string())?;
    let bytes =
        crate::library_pane::read_open_regular(&source, &meta, size).map_err(|e| e.to_string())?;
    if crate::docs::file_identity(&source).map_err(|e| e.to_string())? != source_id
        || bytes.len() != size
        || sha256_hex(&bytes) != record.source.sha256
    {
        return Err("the source changed before recycling".into());
    }
    if !revisions.bindings_current() {
        openable.clear();
        return Err("the notes or their listing changed before recycling".into());
    }
    drop(source);
    bin.recycle(&req.source)?;
    record.source.recycled = true;
    if let Err(e) = checkpoint.save(record) {
        report.close_error = Some(e.to_string());
    }
    Ok(())
}

/// The log is optional. Refuse streams and aliases instead of letting them delay completion.
pub(super) fn note_done(record_path: &Path, state: &str) -> io::Result<()> {
    let parent = record_path
        .parent()
        .ok_or_else(|| io::Error::other("the record has no folder"))?;
    if !parent.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("the run folder changed"));
    }
    let path = record_path.with_extension("done");
    let mut options = std::fs::File::options();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > RECORD_MAX as u64 {
        return Err(io::Error::other(
            "the activity log is not a small regular file",
        ));
    }
    writeln!(file, "{} {state}", runs::now_utc().1)
}

#[cfg(test)]
type PathHook = std::cell::Cell<Option<Box<dyn FnOnce(&Path)>>>;

#[cfg(test)]
type SyncHook = std::cell::RefCell<Option<Box<dyn Fn(&Path)>>>;

#[cfg(test)]
thread_local! {
    pub(super) static SYNC_DIRECTORY_ERROR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    pub(super) static SYNC_DIRECTORY: SyncHook = const { std::cell::RefCell::new(None) };
    pub(super) static BEFORE_DISPOSE_MOVE: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_DISPOSE: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_CHECKPOINT: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static AFTER_PUBLISH: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_RECYCLE: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_VERIFY: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
#[test]
fn a_read_only_record_is_refused_before_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("run.json");
    std::fs::write(&record, b"keep").unwrap();
    let mut mode = record.metadata().unwrap().permissions();
    let original = mode.clone();
    mode.set_readonly(true);
    std::fs::set_permissions(&record, mode).unwrap();
    let result = keep_mode(&record);
    std::fs::set_permissions(&record, original).unwrap();
    assert!(result.unwrap_err().to_string().contains("read-only"));
    assert_eq!(std::fs::read(record).unwrap(), b"keep");
}
