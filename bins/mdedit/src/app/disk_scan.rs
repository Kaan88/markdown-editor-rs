//! Cancellable filesystem work. A superseding request drops the old receiver and stops its scan.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

pub(super) fn cancelled(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "the check was cancelled",
        ));
    }
    Ok(())
}

pub(super) struct Scan<T> {
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<T>,
}

impl<T: Send + 'static> Scan<T> {
    pub(super) fn start(
        name: &str,
        serial: &'static Mutex<()>,
        wake: impl FnOnce() + Send + 'static,
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let Ok(_serial) = serial.lock() else { return };
                if cancelled(&flag).is_ok() {
                    let result = work(&flag);
                    if cancelled(&flag).is_ok()
                        && send.send(result).is_ok()
                        && cancelled(&flag).is_ok()
                    {
                        wake();
                    }
                }
            })?;
        Ok(Self { stop, result })
    }

    pub(super) fn take(&self) -> Option<T> {
        self.result.try_recv().ok()
    }

    pub(super) fn wait(&self) -> Option<T> {
        self.result
            .recv_timeout(std::time::Duration::from_secs(15))
            .ok()
    }
}

impl<T> Drop for Scan<T> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Revisions of the inputs used by a worker. A missing note or directory is also an
/// input, since it can acquire a new link before the window commits.
#[derive(Default)]
pub(crate) struct Revisions {
    paths: HashMap<PathBuf, Revision>,
    groups: Option<(PathBuf, Revision, HashSet<PathBuf>)>,
}

#[derive(PartialEq, Eq)]
enum Revision {
    Missing,
    Present {
        modified: std::time::SystemTime,
        created: Option<std::time::SystemTime>,
        len: u64,
        kind: std::fs::FileType,
        #[cfg(unix)]
        inode: (u64, u64, i64, i64),
    },
}

impl Revision {
    fn read(path: &Path) -> io::Result<Self> {
        let m = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::Missing),
            Err(e) => return Err(e),
        };
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self::Present {
            modified: m.modified()?,
            created: m.created().ok(),
            len: m.len(),
            kind: m.file_type(),
            #[cfg(unix)]
            inode: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        })
    }
}

impl Revisions {
    pub(crate) fn watch_group_dir(&mut self, path: &Path) -> io::Result<()> {
        self.groups = Some((path.to_owned(), Revision::read(path)?, HashSet::new()));
        Ok(())
    }

    pub(crate) fn group_entry(&mut self, path: &Path) {
        if let Some((_, _, entries)) = &mut self.groups {
            entries.insert(path.to_owned());
        }
    }

    fn group_dir_current(&self) -> bool {
        let Some((dir, revision, expected)) = &self.groups else {
            return true;
        };
        if Revision::read(dir).is_ok_and(|now| now == *revision) {
            return true;
        }
        // The run writer and the opened-notes log also touch the library directory.
        // Revisit names only when its timestamp changed. The group files are checked separately.
        let Ok(read) = std::fs::read_dir(dir) else {
            return false;
        };
        let mut found = HashSet::new();
        for (i, entry) in read.enumerate() {
            let Ok(entry) = entry else { return false };
            if i >= 20_000 {
                return false;
            }
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
            {
                if !expected.contains(&path) {
                    return false;
                }
                found.insert(path);
            }
        }
        found == *expected
    }

    pub(crate) fn watch(&mut self, path: &Path) -> io::Result<()> {
        if !self.paths.contains_key(path) {
            self.paths.insert(path.to_owned(), Revision::read(path)?);
        }
        Ok(())
    }

    pub(super) fn refresh(&mut self, path: &Path) -> io::Result<()> {
        if let Some(rev) = self.paths.get_mut(path) {
            *rev = Revision::read(path)?;
        }
        Ok(())
    }

    pub(crate) fn current(&self) -> bool {
        self.group_dir_current()
            && self
                .paths
                .iter()
                .all(|(p, rev)| Revision::read(p).is_ok_and(|now| now == *rev))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn superseded_scan_delivers_and_wakes_only_for_the_current_job() {
        static SERIAL: Mutex<()> = Mutex::new(());
        let (started, entered) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (awake, wakes) = mpsc::channel();
        let old_wake = awake.clone();
        let first = Scan::start(
            "old-scan",
            &SERIAL,
            move || {
                let _ = old_wake.send(1);
            },
            move |stop| {
                started.send(()).unwrap();
                wait.recv().unwrap();
                assert!(cancelled(stop).is_err());
                1
            },
        )
        .unwrap();
        entered
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        drop(first);
        let second = Scan::start(
            "new-scan",
            &SERIAL,
            move || {
                let _ = awake.send(2);
            },
            |_| 2,
        )
        .unwrap();
        release.send(()).unwrap();
        assert_eq!(
            wakes
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            2
        );
        assert_eq!(second.wait(), Some(2));
    }
}
