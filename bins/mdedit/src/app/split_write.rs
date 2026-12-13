//! App-side Split writer for the pinned toolkit, whose read-back opens by pathname
//! without bounds. It uses the same signed run record and library gate as toolkit Split.

use crate::library_pane::read_regular_own_path;
use mdedit_core::runs::{
    self, Failure, Gate, Kind, Link, NoteRec, Original, Record, Report, Request, State,
};
use mdshared_app::{paths::comparable, update::sha256_hex};
use std::io::{self, Write};
use std::path::{Component, Path};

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

fn record_bytes(path: &Path) -> io::Result<Vec<u8>> {
    read_regular_own_path(path, RECORD_MAX)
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
    bytes: Vec<u8>,
    _lock: std::fs::File,
}

impl<'a> Checkpoint<'a> {
    fn open(path: &'a Path, library: &'a Path, initial: &Record) -> io::Result<Self> {
        let lock = guard(path, library)?;
        let bytes = record_bytes(path)?;
        if !same_record(&bytes, library, initial) {
            return Err(io::Error::other("the run record changed"));
        }
        Ok(Self {
            path,
            library,
            bytes,
            _lock: lock,
        })
    }

    fn save(&mut self, record: &Record) -> io::Result<()> {
        let stage = tempfile::Builder::new()
            .prefix("mdedit-split-run-")
            .tempdir()?;
        let signed = record.create(stage.path())?;
        let next = record_bytes(&signed)?;
        if !same_record(&next, self.library, record) {
            return Err(io::Error::other(
                "the run checkpoint could not be read back",
            ));
        }
        if record_bytes(self.path)? != self.bytes {
            return Err(io::Error::other("the run record changed"));
        }
        #[cfg(test)]
        BEFORE_CHECKPOINT.with(|hook| {
            if let Some(hook) = hook.take() {
                hook(self.path);
            }
        });
        mdshared_app::files::replace(self.path, &next)?;
        self.bytes = next;
        Ok(())
    }
}

fn creation_identity(file: &std::fs::File) -> io::Result<String> {
    let id = crate::docs::file_identity(file)?;
    // Birth time rules out a newly allocated file reusing a deleted file's inode.
    let birth = file.metadata()?.created().ok();
    Ok(format!("{CREATED}{id:?} {birth:?}"))
}

fn publish_note(
    note: &runs::NewNote,
    at: usize,
    record: &mut Record,
    checkpoint: &mut Checkpoint<'_>,
) -> io::Result<bool> {
    if note.already || note.path.symlink_metadata().is_ok() {
        return Ok(false);
    }
    let parent = note
        .path
        .parent()
        .ok_or_else(|| io::Error::other("the note has no folder"))?;
    let stage = tempfile::Builder::new()
        .prefix(".mdedit-split-")
        .tempdir_in(parent)?;
    let draft = stage.path().join("note");
    let mut file = std::fs::File::create_new(&draft)?;
    file.write_all(note.text.as_bytes())?;
    file.sync_all()?;
    let identity = creation_identity(&file)?;
    record.notes[at].created = true;
    record.originals.push(Original {
        path: note.path.clone(),
        sha256: record.notes[at].sha256.clone(),
        written: String::new(),
        len: note.text.len() as u64,
        bom: false,
        text: identity,
    });
    // The checkpoint comes first. If this process stops before publication, the destination
    // is either absent or has a different identity, and Undo keeps it.
    if let Err(e) = checkpoint.save(record) {
        record.notes[at].created = false;
        record.originals.pop();
        return Err(e);
    }
    match crate::docs::move_no_replace(&draft, &note.path) {
        Ok(()) => Ok(true),
        Err(e) => {
            record.notes[at].created = false;
            record.originals.pop();
            checkpoint.save(record)?;
            if e.kind() == io::ErrorKind::AlreadyExists {
                Ok(false)
            } else {
                Err(e)
            }
        }
    }
}

/// The pinned Undo checks the digest. For a Split that saved receipts it must also check the
/// created descriptor, including when disposal uses the system's recoverable bin.
pub(super) struct OwnedNotes<'a, B> {
    pub record: &'a Record,
    pub bin: B,
}

impl<B: runs::Bin> OwnedNotes<'_, B> {
    fn check(&self, path: &Path) -> Result<(), String> {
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
            return Ok(());
        }
        let belongs = self
            .record
            .originals
            .iter()
            .find(|o| o.path == path)
            .is_some_and(|receipt| {
                let Ok((file, _)) = crate::library_pane::open_regular(path) else {
                    return false;
                };
                if !creation_identity(&file).is_ok_and(|identity| identity == receipt.text) {
                    return false;
                }
                use std::io::Read;
                let mut bytes = Vec::new();
                file.take(receipt.len.min(runs::DIGEST_MAX_BYTES) + 1)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && bytes.len() as u64 == receipt.len
                    && sha256_hex(&bytes) == receipt.sha256
            });
        if belongs {
            Ok(())
        } else {
            Err("the file is not the note this Split created".into())
        }
    }
}

impl<B: runs::Bin> runs::Bin for OwnedNotes<'_, B> {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.check(path)?;
        self.bin.recycle(path)
    }

    fn may_remove(&mut self, path: &Path) -> Result<(), String> {
        self.check(path)?;
        self.bin.may_remove(path)
    }

    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        self.bin.may_write(path)
    }

    fn recoverable(&self) -> bool {
        self.bin.recoverable()
    }

    fn removes_for_good(&self) -> bool {
        self.bin.removes_for_good()
    }

    fn removes_for_good_at(&self, path: &Path) -> bool {
        self.bin.removes_for_good_at(path)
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
    for (i, note) in req.notes.iter().enumerate() {
        let failure = |why| Failure {
            path: note.path.clone(),
            why,
        };
        if !inside(&note.path) {
            report.note_failures.push(failure(
                "it is outside the library and the group's folder".into(),
            ));
            continue;
        }
        let created = match publish_note(note, i, &mut record, &mut checkpoint) {
            Ok(created) => created,
            Err(e) => {
                report.note_failures.push(failure(e.to_string()));
                continue;
            }
        };
        if !created && let Err(why) = verify(&note.path, &note.text) {
            report.note_failures.push(failure(why));
            continue;
        }
        record.notes[i].created = created;
        if created {
            report.notes_written.push(note.path.clone());
            #[cfg(test)]
            AFTER_PUBLISH.with(|hook| {
                if let Some(hook) = hook.take() {
                    hook(&path);
                }
            });
        } else {
            report.notes_present.push(note.path.clone());
        }
        written.push(note);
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
    pub(super) static BEFORE_CHECKPOINT: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static AFTER_PUBLISH: PathHook = const { std::cell::Cell::new(None) };
    pub(super) static BEFORE_VERIFY: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}
