//! App-side Split writer for the pinned toolkit, whose read-back opens by pathname
//! without bounds. It uses the same signed run record and library gate as toolkit Split.

use crate::library_pane::read_regular_own_path;
use mdedit_core::runs::{self, Failure, Gate, Kind, Link, NoteRec, Record, Report, Request, State};
use mdshared_app::{files::create_new, paths::comparable, update::sha256_hex};
use std::io;
use std::path::{Component, Path};

pub(super) fn verify(path: &Path, expected: &str) -> Result<(), String> {
    let bytes = read_regular_own_path(path, expected.len()).map_err(|e| e.to_string())?;
    if bytes == expected.as_bytes() {
        Ok(())
    } else {
        Err("does not read back the same".into())
    }
}

/// The pinned Split implementation uses this lock for the filesystem phases. The public
/// checkpoint API acquires it itself, so the caller must release it to save each checkpoint.
fn guard(path: &Path, library: &Path, expected: &Record) -> io::Result<std::fs::File> {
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
    same_record(path, library, expected)?;
    Ok(lock)
}

fn same_record(path: &Path, library: &Path, expected: &Record) -> io::Result<()> {
    if runs::load(path, library)
        .is_some_and(|now| now == *expected || now.to_json(library) == expected.to_json(library))
    {
        Ok(())
    } else {
        Err(io::Error::other("the run record changed"))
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
    let baseline = record.clone();
    let lock = match guard(&path, &req.library, &baseline) {
        Ok(lock) => lock,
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
        let created = if note.already {
            false
        } else {
            match create_new(&note.path, note.text.as_bytes()) {
                Ok(()) => true,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
                Err(e) => {
                    report.note_failures.push(failure(e.to_string()));
                    continue;
                }
            }
        };
        if !created && let Err(why) = verify(&note.path, &note.text) {
            report.note_failures.push(failure(why));
            continue;
        }
        record.notes[i].created = created;
        if created {
            report.notes_written.push(note.path.clone());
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
    drop(lock);
    if let Err(e) =
        same_record(&path, &req.library, &baseline).and_then(|()| record.close(&path, &req.library))
    {
        report.close_error = Some(e.to_string());
        report.record = Some(record);
        return report;
    }
    let checkpoint = record.clone();
    let lock = match guard(&path, &req.library, &checkpoint) {
        Ok(lock) => lock,
        Err(e) => {
            report.close_error = Some(e.to_string());
            report.record = Some(record);
            return report;
        }
    };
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
    drop(lock);
    match same_record(&path, &req.library, &checkpoint)
        .and_then(|()| record.close(&path, &req.library))
    {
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
thread_local! {
    pub(super) static BEFORE_VERIFY: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}
