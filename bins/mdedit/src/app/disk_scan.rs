//! Cancellable filesystem work. A superseding request drops the old receiver and stops its scan.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};

pub(crate) fn cancelled(stop: &AtomicBool) -> io::Result<()> {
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

type Task = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(super) struct Worker(Option<Arc<WorkerState>>);

#[derive(Default)]
struct WorkerState {
    queue: Mutex<Queue>,
    ready: Condvar,
}

#[derive(Default)]
struct Queue {
    pending: Option<Task>,
    closed: bool,
}

impl Worker {
    pub(super) fn ensure(&mut self, name: &str) -> io::Result<()> {
        if self.0.is_none() {
            let state = Arc::new(WorkerState::default());
            let worker = state.clone();
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || {
                    loop {
                        let mut queue = worker.queue.lock().unwrap();
                        while !queue.closed && queue.pending.is_none() {
                            queue = worker.ready.wait(queue).unwrap();
                        }
                        if queue.closed {
                            return;
                        }
                        let task = queue.pending.take();
                        drop(queue);
                        if let Some(task) = task {
                            task();
                        }
                    }
                })?;
            self.0 = Some(state);
        }
        Ok(())
    }

    pub(super) fn start<T: Send + 'static>(
        &mut self,
        name: &str,
        wake: impl FnOnce() + Send + 'static,
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> io::Result<Scan<T>> {
        self.ensure(name)?;
        let state = self
            .0
            .as_ref()
            .ok_or_else(|| io::Error::other("worker did not start"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (send, result) = mpsc::channel();
        state.queue.lock().unwrap().pending = Some(Box::new(move || {
            if cancelled(&flag).is_ok() {
                let result = work(&flag);
                if cancelled(&flag).is_ok() && send.send(result).is_ok() && cancelled(&flag).is_ok()
                {
                    wake();
                }
            }
        }));
        state.ready.notify_one();
        Ok(Scan { stop, result })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(state) = &self.0 {
            let mut queue = state.queue.lock().unwrap();
            queue.closed = true;
            queue.pending = None;
            state.ready.notify_one();
        }
    }
}

impl<T> Scan<T> {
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

pub(super) type WindowRead = Box<dyn FnOnce(&mut super::App) + Send>;

#[derive(Default)]
pub(super) struct HistoryWorker {
    jobs: Option<mpsc::Sender<Task>>,
    ready: Option<mpsc::Receiver<WindowRead>>,
    deliver: Option<mpsc::Sender<WindowRead>>,
}

impl HistoryWorker {
    pub(super) fn submit<T: Send + 'static>(
        &mut self,
        wake: impl FnOnce(super::Wake) + Send + 'static,
        run: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut super::App, T) + Send + 'static,
    ) -> io::Result<()> {
        if self.jobs.is_none() {
            let (send, jobs) = mpsc::channel::<Task>();
            let (deliver, ready) = mpsc::channel();
            std::thread::Builder::new()
                .name("write-history".into())
                .spawn(move || {
                    for job in jobs {
                        job();
                    }
                })?;
            self.jobs = Some(send);
            self.ready = Some(ready);
            self.deliver = Some(deliver);
        }
        let deliver = self.deliver.as_ref().unwrap().clone();
        self.jobs
            .as_ref()
            .unwrap()
            .send(Box::new(move || {
                let answer = run();
                if deliver
                    .send(Box::new(move |app| apply(app, answer)))
                    .is_ok()
                {
                    wake(super::Wake::HistoryReady);
                }
            }))
            .map_err(|_| io::Error::other("the instruction history worker stopped"))
    }

    pub(super) fn take(&self) -> Option<WindowRead> {
        self.ready.as_ref()?.try_recv().ok()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ReadLane {
    Runs,
    TaskOpen,
    TaskPrompts,
    TaskFiles,
    Parts,
    SplitPrompts,
    LibraryMenu,
    LibraryMove,
    NoteOpen,
    RecycleBin,
}

impl<T: Send + 'static> Scan<T> {
    fn spawn(
        name: &str,
        wake: impl FnOnce() + Send + 'static,
        read: impl FnOnce(&AtomicBool) -> Option<T> + Send + 'static,
    ) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (send, result) = mpsc::channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                if cancelled(&flag).is_ok()
                    && let Some(value) = read(&flag)
                    && cancelled(&flag).is_ok()
                    && send.send(value).is_ok()
                    && cancelled(&flag).is_ok()
                {
                    wake();
                }
            })?;
        Ok(Scan { stop, result })
    }
}

pub(super) type WorkflowRefresh = (Vec<crate::docs::DiskStamp>, Option<crate::ui::FilesRead>);

impl super::App {
    pub(super) fn cancel_workflow_read(&mut self, lane: ReadLane) {
        self.workflow_reads.retain(|(current, _)| *current != lane);
    }

    pub(super) fn read_for_workflow<T: Send + 'static>(
        &mut self,
        lane: ReadLane,
        read: impl FnOnce(&AtomicBool) -> T + Send + 'static,
        apply: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        self.cancel_workflow_read(lane);
        if self.split_runs_inline() || self.args.shot.is_some() {
            apply(self, read(&AtomicBool::new(false)));
            return;
        }
        let wake = self.docs.waker();
        match Scan::spawn(
            "read-workflow",
            move || wake(super::Wake::WorkflowRead),
            move |stop| {
                let result = read(stop);
                let deliver: WindowRead = Box::new(move |app| apply(app, result));
                Some(deliver)
            },
        ) {
            Ok(job) => self.workflow_reads.push((lane, job)),
            Err(why) => self
                .docs
                .fail_toast(&format!("Could not start the file check: {why}")),
        }
    }

    pub(super) fn take_workflow_read(&mut self) {
        while let Some((i, apply)) = self
            .workflow_reads
            .iter()
            .enumerate()
            .find_map(|(i, (_, job))| job.take().map(|send| (i, send)))
        {
            self.workflow_reads.swap_remove(i);
            apply(self);
        }
    }

    pub(super) fn workflow_refresh_tabs(&mut self) {
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.docs.check_changed();
            self.ui.tree.refresh();
            return;
        }
        let tracked = self.docs.tracked_paths();
        let files = self.ui.tree.scan();
        let wake = self.docs.waker();
        self.workflow_tabs = None;
        if let Ok(job) = Scan::spawn(
            "refresh-written-tabs",
            move || wake(super::Wake::WorkflowTabs),
            move |stop| {
                let tree = files.map(|files| files.read(stop));
                cancelled(stop).ok()?;
                Some((crate::docs::read_disk_stamps(tracked), tree))
            },
        ) {
            self.workflow_tabs = Some(job);
        }
    }

    pub(super) fn take_workflow_tabs(&mut self) {
        if let Some((stamps, tree)) = self.workflow_tabs.as_ref().and_then(Scan::take) {
            self.workflow_tabs = None;
            self.docs.apply_disk_stamps(stamps);
            if tree.is_some_and(|tree| self.ui.tree.install(tree)) {
                if let Some(path) = self.last_active.clone() {
                    self.scroll_to_active_file(&path);
                }
                self.redraw();
            }
        }
    }
}

/// Revisions of the inputs used by a worker. A missing note or directory is also an
/// input, since it can acquire a new link before the window commits.
#[derive(Clone, Default)]
pub(crate) struct Revisions {
    paths: HashMap<PathBuf, Revision>,
    listings: HashMap<PathBuf, (usize, String)>,
    notes: HashMap<PathBuf, (usize, String)>,
    targets: HashMap<PathBuf, Target>,
    directories: HashMap<PathBuf, HashSet<PathBuf>>,
    groups: Option<(PathBuf, HashSet<PathBuf>)>,
    pub(crate) ownership_limit_hit: bool,
}

#[derive(Clone, PartialEq, Eq)]
enum Revision {
    Missing,
    Present {
        modified: std::time::SystemTime,
        created: Option<std::time::SystemTime>,
        len: u64,
        kind: std::fs::FileType,
        #[cfg(unix)]
        inode: (u64, u64, i64, i64),
        #[cfg(windows)]
        change_time: Option<(crate::docs::FileIdentity, i64)>,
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
            #[cfg(windows)]
            change_time: if m.is_file() {
                change_time(path).ok()
            } else {
                None
            },
        })
    }
}

#[cfg(windows)]
fn change_time(path: &Path) -> io::Result<(crate::docs::FileIdentity, i64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
    };
    let (file, _) = crate::library_pane::open_regular(path)?;
    let mut info = FILE_BASIC_INFO::default();
    // SAFETY: the handle is live and info is the writable buffer for this information class.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if info.ChangeTime == 0 {
        return Err(io::Error::other(
            "the filesystem does not provide a file change time",
        ));
    }
    Ok((crate::docs::file_identity(&file)?, info.ChangeTime))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Missing,
    Other,
    File(crate::docs::FileIdentity),
}

impl Target {
    fn read(path: &Path) -> io::Result<Self> {
        match crate::docs::path_identity(path) {
            Ok(id) => Ok(Self::File(id)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::Missing),
            Err(_) if std::fs::metadata(path).is_ok_and(|m| !m.is_file()) => Ok(Self::Other),
            Err(e) => Err(e),
        }
    }
}

pub(crate) fn charge(budget: &mut usize) -> io::Result<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| io::Error::other("directory check budget exhausted"))?;
    Ok(())
}

fn markdown_members(path: &Path, budget: &mut usize) -> io::Result<HashSet<PathBuf>> {
    charge(budget)?;
    let mut result = HashSet::new();
    match std::fs::read_dir(path) {
        Ok(entries) => {
            for (i, entry) in entries.enumerate() {
                charge(budget)?;
                if i >= 20_000 {
                    return Err(io::Error::other("directory has too many entries"));
                }
                let path = entry?.path();
                if crate::docs::is_markdown_name(&path) {
                    result.insert(path);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(result)
}

impl Revisions {
    pub(crate) fn watch_group_dir(&mut self, path: &Path) {
        self.groups = Some((path.to_owned(), HashSet::new()));
    }

    pub(crate) fn group_entry(&mut self, path: &Path) {
        if let Some((_, entries)) = &mut self.groups {
            entries.insert(path.to_owned());
        }
    }

    pub(crate) fn group_bytes(&mut self, path: &Path, bytes: &[u8]) {
        self.listings.insert(
            path.to_owned(),
            (bytes.len(), mdshared_app::update::sha256_hex(bytes)),
        );
    }

    pub(crate) fn note_bytes(&mut self, path: &Path, bytes: &[u8]) {
        self.notes.insert(
            path.to_owned(),
            (bytes.len(), mdshared_app::update::sha256_hex(bytes)),
        );
    }

    pub(super) fn note_copied(&mut self, from: &Path, to: &Path) {
        if let Some(digest) = self.notes.get(from).cloned() {
            self.notes.insert(to.to_owned(), digest);
            if let Some(revision) = self.paths.get(from).cloned() {
                self.paths.entry(to.to_owned()).or_insert(revision);
            }
        }
    }

    fn bytes_current(bytes: &HashMap<PathBuf, (usize, String)>) -> bool {
        bytes.iter().all(|(path, (len, digest))| {
            crate::library_pane::read_regular_bounded(path, *len).is_ok_and(|bytes| {
                #[cfg(test)]
                DURING_HASH.with(|hook| {
                    if let Some(hook) = hook.take() {
                        hook();
                    }
                });
                mdshared_app::update::sha256_hex(&bytes) == *digest
            })
        })
    }

    pub(crate) fn listings_current(&self) -> bool {
        // Listed aliases can appear while the group contents are being read. Check their
        // bindings after the bulk reads, immediately before the caller acts.
        Self::bytes_current(&self.listings) && self.current()
    }

    fn group_dir_current(&self, budget: &mut usize) -> bool {
        let Some((dir, expected)) = &self.groups else {
            return true;
        };
        // Group names are a separate part of the proof. Timestamp granularity can hide
        // a new entry even when all of the previously read groups are unchanged.
        if charge(budget).is_err() {
            return false;
        }
        let Ok(read) = std::fs::read_dir(dir) else {
            return false;
        };
        let mut found = HashSet::new();
        for (i, entry) in read.enumerate() {
            let Ok(entry) = entry else { return false };
            if charge(budget).is_err() || i >= 20_000 {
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

    /// Resolve through aliases, including missing targets that can later appear.
    pub(crate) fn watch_target(
        &mut self,
        path: &Path,
    ) -> io::Result<Option<crate::docs::FileIdentity>> {
        let target = match self.targets.entry(path.to_owned()) {
            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::hash_map::Entry::Vacant(entry) => *entry.insert(Target::read(path)?),
        };
        Ok(match target {
            Target::File(id) => Some(id),
            _ => None,
        })
    }

    pub(crate) fn watch_directory(
        &mut self,
        path: &Path,
        budget: &mut usize,
    ) -> io::Result<Vec<PathBuf>> {
        let names = markdown_members(path, budget)?;
        let mut paths: Vec<_> = names.iter().cloned().collect();
        paths.sort();
        self.directories.insert(path.to_owned(), names);
        Ok(paths)
    }

    /// Update only what this mutation accounts for. In particular a new Markdown file in a
    /// watched parent still invalidates ownership after an unrelated rename in that directory.
    pub(super) fn changed(&mut self, paths: &[(&Path, bool)], budget: &mut usize) -> bool {
        let mut parents = HashSet::new();
        for &(path, present) in paths {
            if !present {
                self.notes.remove(path);
            }
            if let Some(rev) = self.paths.get_mut(path) {
                let Ok(now) = Revision::read(path) else {
                    return false;
                };
                *rev = now;
            }
            if let Some(rev) = self.targets.get_mut(path) {
                let Ok(now) = Target::read(path) else {
                    return false;
                };
                *rev = now;
            }
            let Some(parent) = path.parent() else {
                continue;
            };
            if let Some(names) = self.directories.get_mut(parent) {
                if crate::docs::is_markdown_name(path) {
                    if present {
                        names.insert(path.to_owned());
                    } else {
                        names.remove(path);
                    }
                }
                parents.insert(parent);
            }
        }
        for (parent, names) in &self.directories {
            if parents.contains(parent.as_path())
                && !markdown_members(parent, budget).is_ok_and(|found| found == *names)
            {
                return false;
            }
        }
        true
    }

    pub(super) fn move_listings_current(&self, budget: &mut usize) -> bool {
        Self::bytes_current(&self.listings) && self.bindings_with_budget(budget)
    }

    pub(super) fn picture_inputs_within_limit(&self) -> bool {
        let size = self
            .notes
            .values()
            .fold(0usize, |total, (len, _)| total.saturating_add(*len));
        #[cfg(windows)]
        if self.notes.keys().any(|path| {
            !matches!(
                self.paths.get(path),
                Some(Revision::Present {
                    change_time: Some(_),
                    ..
                })
            )
        }) {
            return false;
        }
        size <= crate::move_carry::OWNERSHIP_BYTES_MAX
    }

    pub(crate) fn current(&self) -> bool {
        Self::bytes_current(&self.notes) && self.bindings_current()
    }

    pub(super) fn bindings_current(&self) -> bool {
        let mut budget = usize::MAX;
        self.bindings_with_budget(&mut budget)
    }

    pub(super) fn bindings_with_budget(&self, budget: &mut usize) -> bool {
        self.group_dir_current(budget)
            && self
                .directories
                .iter()
                .all(|(p, names)| markdown_members(p, budget).is_ok_and(|now| now == *names))
            && self.paths.iter().all(|(p, rev)| {
                charge(budget).is_ok() && Revision::read(p).is_ok_and(|now| now == *rev)
            })
            && self.targets.iter().all(|(p, rev)| {
                charge(budget).is_ok() && Target::read(p).is_ok_and(|now| now == *rev)
            })
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static DURING_HASH: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_note_still_constrains_ownership_of_later_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let before = dir.path().join("from.md");
        let after = dir.path().join("to.md");
        let text = b"![An image](other.png)";
        std::fs::write(&before, text).unwrap();
        let mut revisions = Revisions::default();
        revisions.note_bytes(&before, text);
        std::fs::rename(&before, &after).unwrap();
        revisions.note_copied(&before, &after);
        let mut budget = usize::MAX;
        assert!(revisions.changed(&[(&before, false), (&after, true)], &mut budget));
        assert!(revisions.current());
        std::fs::write(after, b"![An image](owned.png)").unwrap();
        assert!(!revisions.current());
    }

    #[test]
    fn an_own_rename_cannot_absorb_a_new_note_in_the_same_directory() {
        let dir = tempfile::tempdir().unwrap();
        let before = dir.path().join("from.md");
        let after = dir.path().join("to.md");
        std::fs::write(&before, "# Moved").unwrap();
        let mut revisions = Revisions::default();
        let mut setup_budget = usize::MAX;
        revisions
            .watch_directory(dir.path(), &mut setup_budget)
            .unwrap();
        std::fs::rename(&before, &after).unwrap();
        std::fs::write(dir.path().join("new-reader.md"), "![](picture.png)").unwrap();
        let mut budget = usize::MAX;
        assert!(!revisions.changed(&[(&before, false), (&after, true)], &mut budget));
        assert!(!revisions.current());
    }

    #[test]
    fn superseded_scan_delivers_and_wakes_only_for_the_current_job() {
        let mut worker = Worker::default();
        let (started, entered) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (awake, wakes) = mpsc::channel();
        let old_wake = awake.clone();
        let first = worker
            .start(
                "old-scan",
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
        let superseded: Vec<_> = (0..64)
            .map(|_| {
                worker
                    .start(
                        "must-not-start",
                        || panic!("superseded wake"),
                        |_| panic!("superseded pending scan ran"),
                    )
                    .unwrap()
            })
            .collect();
        let second = worker
            .start(
                "new-scan",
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
        assert!(superseded.iter().all(|scan| scan.wait().is_none()));
    }
}

#[cfg(test)]
mod workflow_tests {
    use super::*;
    use crate::app::files_tests::app;
    use std::time::Duration;

    #[test]
    fn r11_independent_and_replacement_reads_bypass_a_stalled_workflow() {
        let mut a = app();
        a.split_background_in_test = true;
        let (release, stalled) = mpsc::channel::<()>();
        let (entered, waiting) = mpsc::channel();
        let (observed, was_cancelled) = mpsc::channel();
        a.read_for_workflow(
            ReadLane::Runs,
            move |stop| {
                entered.send(()).unwrap();
                let _ = stalled.recv_timeout(Duration::from_secs(5));
                observed.send(cancelled(stop).is_err()).unwrap();
            },
            |_, ()| panic!("abandoned result reached the window"),
        );
        waiting.recv_timeout(Duration::from_secs(2)).unwrap();
        a.read_for_workflow(ReadLane::TaskPrompts, |_| (), |_, ()| {});
        let delivered = a
            .workflow_reads
            .iter()
            .find(|(lane, _)| *lane == ReadLane::TaskPrompts)
            .unwrap()
            .1
            .result
            .recv_timeout(Duration::from_secs(2));
        assert!(
            delivered.is_ok(),
            "an unrelated request waited behind a stalled one"
        );
        a.read_for_workflow(ReadLane::Runs, |_| (), |_, ()| {});
        let delivered = a
            .workflow_reads
            .iter()
            .find(|(lane, _)| *lane == ReadLane::Runs)
            .unwrap()
            .1
            .result
            .recv_timeout(Duration::from_secs(2));
        assert!(
            delivered.is_ok(),
            "the new request waited for the abandoned read"
        );
        release.send(()).unwrap();
        assert!(was_cancelled.recv_timeout(Duration::from_secs(2)).unwrap());
    }
}
