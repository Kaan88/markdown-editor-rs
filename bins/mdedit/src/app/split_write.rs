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

fn record_bytes(path: &Path) -> io::Result<(crate::docs::FileIdentity, Vec<u8>)> {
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
        let stage = tempfile::Builder::new()
            .prefix(".mdedit-split-run-")
            .tempdir_in(parent)?;
        let draft = record.create(stage.path())?;
        // The pinned public close API signs against the supplied library root. Only the
        // private draft is handed to it, so relative paths survive moving the library.
        record.close(&draft, self.library)?;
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
            || !entry_is(stage.path(), std::fs::Metadata::is_dir)
            || !entry_is(
                &stage.path().join(runs::RUNS_DIR),
                std::fs::Metadata::is_dir,
            )
            || !entry_is(&draft, std::fs::Metadata::is_file)
            || !entry_is(self.path, std::fs::Metadata::is_file)
        {
            return Err(io::Error::other(format!(
                "the run record changed. It was kept at {}",
                self.path.display()
            )));
        }
        // Rename the entry. The pinned files::replace resolves the destination's symlink.
        std::fs::rename(&draft, self.path)?;
        self.current = next;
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
    _stage: tempfile::TempDir,
    path: PathBuf,
    receipt: Original,
}

fn stage_note(note: &runs::NewNote, digest: &str) -> io::Result<Option<Draft>> {
    if note.already || note.path.symlink_metadata().is_ok() {
        return Ok(None);
    }
    let parent = note
        .path
        .parent()
        .ok_or_else(|| io::Error::other("the note has no folder"))?;
    let stage = tempfile::Builder::new()
        .prefix(".mdedit-split-")
        .tempdir_in(parent)?;
    let path = stage.path().join("note");
    let mut file = std::fs::File::create_new(&path)?;
    file.write_all(note.text.as_bytes())?;
    file.sync_all()?;
    let receipt = Original {
        path: note.path.clone(),
        sha256: digest.into(),
        written: String::new(),
        len: note.text.len() as u64,
        bom: false,
        text: creation_identity(&file)?,
    };
    Ok(Some(Draft {
        _stage: stage,
        path,
        receipt,
    }))
}

/// Save the identity of every draft in the batch before any of them becomes visible.
fn publish_batch<'a>(
    notes: &'a [runs::NewNote],
    start: usize,
    record: &mut Record,
    checkpoint: &mut Checkpoint<'_>,
    report: &mut Report,
    written: &mut Vec<&'a runs::NewNote>,
) -> io::Result<()> {
    let mut staged = Vec::new();
    for (i, note) in notes.iter().enumerate() {
        let index = start + i;
        match stage_note(note, &record.notes[index].sha256) {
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
    checkpoint.save(record)?;
    let mut unmade = Vec::new();
    for (index, note, draft) in staged {
        match crate::docs::move_no_replace(&draft.path, &note.path) {
            Ok(()) => {
                report.notes_written.push(note.path.clone());
                written.push(note);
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
                if e.kind() == io::ErrorKind::AlreadyExists {
                    existing_note(note, report, written);
                } else {
                    report.note_failures.push(Failure {
                        path: note.path.clone(),
                        why: e.to_string(),
                    });
                }
            }
        }
    }
    record
        .originals
        .retain(|receipt| !unmade.contains(&&receipt.path));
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
                .originals
                .iter()
                .any(|o| o.text.starts_with(CREATED))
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
    let stage = tempfile::Builder::new()
        .prefix(".mdedit-split-undo-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let name = path.file_name().ok_or("the note has no name")?;
    let saved = stage.path().join(name);
    #[cfg(test)]
    BEFORE_DISPOSE.with(|hook| {
        if let Some(hook) = hook.take() {
            hook(path);
        }
    });
    crate::docs::move_no_replace(path, &saved).map_err(|e| e.to_string())?;
    // A recursive temporary-folder cleanup must not remove an unverified file.
    let folder = stage.keep();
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
) -> Report {
    let mut report = Report::default();
    let root = comparable(&req.library);
    let home = comparable(&req.group.home);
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
    record.note_done(&path, "started");
    let mut checkpoint = match Checkpoint::open(&path, &req.library, &record) {
        Ok(checkpoint) => checkpoint,
        Err(e) => {
            report.start_error = Some(format!("The run could not start: {e}"));
            return report;
        }
    };

    for folder in &req.folders {
        let mut missing = Vec::new();
        for dir in folder
            .ancestors()
            .take_while(|d| inside(d) && d.symlink_metadata().is_err())
        {
            missing.push(dir.to_owned());
        }
        let made = missing
            .into_iter()
            .rev()
            .try_for_each(|dir| match std::fs::create_dir(&dir) {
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
            });
        if let Err(e) = made {
            report.folder_failures.push(Failure {
                path: folder.clone(),
                why: e.to_string(),
            });
        }
    }
    if let Err(e) = checkpoint.save(&record) {
        report.close_error = Some(e.to_string());
        report.record = Some(record);
        return report;
    }
    let mut written = Vec::new();
    let first = req.notes.len().min(1);
    let batches = std::iter::once(&req.notes[..first]).chain(req.notes[first..].chunks(128));
    let mut start = 0;
    for batch in batches {
        if let Err(e) = publish_batch(
            batch,
            start,
            &mut record,
            &mut checkpoint,
            &mut report,
            &mut written,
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
    let mut links = Vec::new();
    for note in written {
        if let Err(why) = verify(&note.path, &note.from_source) {
            let failure = |why| Failure {
                path: note.path.clone(),
                why,
            };
            report.check_failures.push(failure(why));
        } else {
            links.push(Link::new(note));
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
            record.note_done(&path, record.state.as_str());
            runs::prune(&req.library, started_secs);
        }
        Err(e) => report.close_error = Some(e.to_string()),
    }
    report.record = Some(record);
    report
}

#[cfg(test)]
type PathHook = std::cell::Cell<Option<Box<dyn FnOnce(&Path)>>>;

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_DISPOSE: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_CHECKPOINT: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static AFTER_PUBLISH: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_VERIFY: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}
