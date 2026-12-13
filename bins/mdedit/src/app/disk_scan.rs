//! Cancellable filesystem work. A superseding request drops the old receiver and stops its scan.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};

pub(super) struct FilesReveal {
    pub(super) path: PathBuf,
    pub(super) navigation: u64,
    pub(super) scroll: f32,
}

pub(super) type FilesUpdate = (crate::ui::FilesRead, Option<FilesReveal>);

pub(crate) fn cancelled(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "the check was cancelled",
        ));
    }
    Ok(())
}

const SETTINGS_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// The lock entry is kept so cooperating processes never open different locks.
pub(super) fn lock_settings_file(path: &Path) -> io::Result<std::fs::File> {
    let mut name = path
        .file_name()
        .ok_or_else(|| io::Error::other("missing settings filename"))?
        .to_os_string();
    name.push(".lock");
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing settings folder"))?;
    std::fs::create_dir_all(parent)?;
    let path = parent.join(name);
    let mut options = std::fs::File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(io::Error::other("the settings lock is not a regular file"));
    }
    let until = std::time::Instant::now() + SETTINGS_LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if std::time::Instant::now() >= until {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "another window holds the saved instructions lock. Try again after it releases the lock",
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
    }
    let (at, _) = crate::library_pane::open_regular_own(&path)?;
    if crate::docs::file_identity(&file)? != crate::docs::file_identity(&at)? {
        return Err(io::Error::other("the settings lock changed"));
    }
    Ok(file)
}

#[derive(PartialEq, Eq)]
struct TextStamp {
    identity: crate::docs::FileIdentity,
    len: u64,
    modified: std::time::SystemTime,
    readonly: bool,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    changed: Option<i64>,
}

impl TextStamp {
    fn of(file: &std::fs::File, meta: &std::fs::Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            identity: crate::docs::file_identity(file)?,
            len: meta.len(),
            modified: meta.modified()?,
            readonly: meta.permissions().readonly(),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            changed: windows_change_time(file).ok(),
        })
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct TextRevision {
    stamp: TextStamp,
    pub bytes: Vec<u8>,
}

pub(super) fn text_revision(path: &Path, max: usize) -> io::Result<Option<TextRevision>> {
    let (file, meta) = match crate::library_pane::open_regular_own(path) {
        Ok(pair) => pair,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let stamp = TextStamp::of(&file, &meta)?;
    let bytes = crate::library_pane::read_open_regular(&file, &meta, max)?;
    #[cfg(test)]
    AFTER_TEXT_READ.with(|hook| {
        if let Some(hook) = hook.take() {
            hook();
        }
    });
    // A sync may have replaced the name while the descriptor was being read.
    let (current, meta) = crate::library_pane::open_regular_own(path)?;
    if TextStamp::of(&current, &meta)? != stamp || bytes.len() as u64 != meta.len() {
        return Err(io::Error::other(
            "the settings file changed while it was read",
        ));
    }
    Ok(Some(TextRevision { stamp, bytes }))
}

pub(super) fn replace_checked_text(
    path: &Path,
    expected: &Option<TextRevision>,
    max: usize,
    text: &str,
) -> io::Result<()> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing settings folder"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(text.as_bytes())?;
    if expected.is_some() {
        let (file, meta) = crate::library_pane::open_regular_own(path)?;
        if meta.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the settings file is read-only",
            ));
        }
        if expected.as_ref().is_none_or(|revision| {
            crate::docs::file_identity(&file).ok() != Some(revision.stamp.identity)
        }) {
            return Err(io::Error::other(
                "the settings file changed while it was being updated",
            ));
        }
        temp.as_file().set_permissions(meta.permissions())?;
    }
    temp.as_file().sync_all()?;
    #[cfg(test)]
    BEFORE_TEXT_REPLACE.with(|hook| {
        if let Some(hook) = hook.take() {
            hook();
        }
    });
    if text_revision(path, max)? != *expected {
        return Err(io::Error::other(
            "the settings file changed while it was being updated",
        ));
    }
    if expected.is_some() {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    parent
        .canonicalize()
        .and_then(|path| super::split_write::sync_dir(&path))
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("the file was updated, but its containing folder could not be synced: {e}"),
            )
        })
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_TEXT_REPLACE: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    static AFTER_TEXT_READ: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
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
pub(super) type WindowWrite = Box<dyn FnOnce(&mut super::App, bool) + Send>;

#[derive(Default)]
pub(super) struct HistoryWorker {
    jobs: Option<mpsc::Sender<Task>>,
    ready: Option<mpsc::Receiver<WindowRead>>,
    deliver: Option<mpsc::Sender<WindowRead>>,
    pub(super) saves: usize,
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
    PartsReply,
    CopyNames,
    AiPrompts,
    SplitPrompts,
    LibraryMenu,
    PaletteLibrary,
    OpenExternal,
    ReplaceFiles,
    LibraryMove,
    NoteOpen,
    RecycleBin,
    SplitPreview,
    UndoPrepare,
    MovePreview,
    DeletePrepare,
    WorkflowWrite,
    History,
    Import,
    #[cfg(target_os = "macos")]
    Clipboard,
}

/// A read carries the generations of the surfaces it can change. The
/// callback can further narrow this to its plan, record, or submitted options.
#[derive(PartialEq, Eq)]
pub(super) struct WindowOrigin {
    navigation: Option<(u64, Option<(mdedit_highlight::DocId, u64)>)>,
    library: Option<(Option<u64>, Option<PathBuf>)>,
    notes: Option<(u64, Option<crate::library_pane::RowId>)>,
    task: Option<(u64, Option<crate::task_ui::TaskKind>)>,
    dialog: Option<Option<u64>>,
    settings: Option<(u64, bool)>,
    runs: Option<(u64, usize, u64, bool)>,
}

impl WindowOrigin {
    fn capture(app: &super::App, lane: ReadLane) -> Self {
        use ReadLane::*;
        #[cfg(target_os = "macos")]
        let clipboard = lane == Clipboard;
        #[cfg(not(target_os = "macos"))]
        let clipboard = false;
        let task = clipboard
            || matches!(
                lane,
                TaskOpen
                    | TaskPrompts
                    | TaskFiles
                    | Parts
                    | PartsReply
                    | CopyNames
                    | SplitPrompts
                    | SplitPreview
                    | MovePreview
                    | DeletePrepare
                    | WorkflowWrite
                    | History
            );
        let navigation = clipboard
            || matches!(
                lane,
                TaskOpen
                    | LibraryMenu
                    | PaletteLibrary
                    | LibraryMove
                    | NoteOpen
                    | Runs
                    | ReplaceFiles
                    | SplitPreview
                    | Import
                    | UndoPrepare
                    | MovePreview
                    | DeletePrepare
                    | WorkflowWrite
            );
        let listing = matches!(
            lane,
            TaskOpen
                | LibraryMenu
                | PaletteLibrary
                | LibraryMove
                | NoteOpen
                | SplitPreview
                | MovePreview
                | DeletePrepare
                | UndoPrepare
                | CopyNames
                | Import
                | WorkflowWrite
        );
        let library = listing || matches!(lane, Runs | SplitPrompts);
        let notes = matches!(
            lane,
            LibraryMenu
                | LibraryMove
                | PaletteLibrary
                | NoteOpen
                | MovePreview
                | DeletePrepare
                | WorkflowWrite
        );
        let dialog = clipboard
            || matches!(
                lane,
                NoteOpen
                    | Runs
                    | TaskOpen
                    | LibraryMove
                    | PaletteLibrary
                    | ReplaceFiles
                    | RecycleBin
                    | UndoPrepare
                    | SplitPreview
                    | MovePreview
                    | DeletePrepare
                    | WorkflowWrite
            );
        let settings = clipboard
            || matches!(
                lane,
                NoteOpen
                    | Runs
                    | TaskOpen
                    | LibraryMove
                    | AiPrompts
                    | ReplaceFiles
                    | PaletteLibrary
                    | SplitPrompts
                    | UndoPrepare
                    | SplitPreview
                    | MovePreview
                    | DeletePrepare
                    | WorkflowWrite
            );
        let runs = matches!(lane, Runs | UndoPrepare | WorkflowWrite);
        Self {
            navigation: navigation.then(|| {
                (
                    app.docs.navigation_revision,
                    app.docs.active_doc().map(|doc| (doc.id, doc.revision)),
                )
            }),
            library: library.then(|| {
                (
                    listing.then_some(app.library_read_revision),
                    app.library_dir(),
                )
            }),
            notes: notes.then(|| {
                (
                    app.ui.library.selection_revision,
                    app.ui.library.cur.and_then(|i| app.ui.library.id_at(i)),
                )
            }),
            task: task.then(|| (app.task_seq, app.task.as_ref().map(|screen| screen.task))),
            dialog: dialog.then(|| app.ui.dialog.as_ref().map(|d| d.serial)),
            settings: settings.then(|| (app.motion.settings_serial, app.ui.settings.is_some())),
            runs: runs.then_some((
                app.runs_generation,
                app.ui.runs.sel,
                app.ui.results.replace.generation,
                app.ui.results.open,
            )),
        }
    }

    pub(super) fn of(app: &super::App, lane: ReadLane) -> Self {
        Self::capture(app, lane)
    }

    pub(super) fn current(&self, app: &super::App, lane: ReadLane) -> bool {
        *self == Self::capture(app, lane)
    }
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

pub(super) enum LibraryPoll {
    Current,
    Read(Box<crate::library_pane::LibraryRead>),
    Retry,
}

/// One active scan and one request to rescan the newest state.
pub(super) struct Refresh<T> {
    pub(super) active: Option<Scan<T>>,
    pending: bool,
    worker: Worker,
}

impl<T> Default for Refresh<T> {
    fn default() -> Self {
        Self {
            active: None,
            pending: false,
            worker: Worker::default(),
        }
    }
}

impl<T: Send + 'static> Refresh<T> {
    fn coalesce(&mut self) -> bool {
        if self.active.is_some() {
            self.pending = true;
            true
        } else {
            false
        }
    }

    fn start(
        &mut self,
        name: &str,
        wake: impl FnOnce() + Send + 'static,
        read: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) {
        self.active = self.worker.start(name, wake, read).ok();
    }

    fn result(&mut self) -> Option<(T, bool)> {
        let result = self.active.as_ref()?.take()?;
        self.active = None;
        Some((result, std::mem::take(&mut self.pending)))
    }
}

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
        if lane != ReadLane::OpenExternal {
            self.cancel_workflow_read(lane);
        }
        if self.split_runs_inline() || self.args.shot.is_some() {
            apply(self, read(&AtomicBool::new(false)));
            return;
        }
        let wake = self.docs.waker();
        let origin = WindowOrigin::of(self, lane);
        match Scan::spawn(
            "read-workflow",
            move || wake(super::Wake::WorkflowRead),
            move |stop| {
                let result = read(stop);
                let deliver: WindowRead = Box::new(move |app| {
                    if origin.current(app, lane) {
                        apply(app, result);
                    }
                });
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
        self.request_tab_stamps();
        self.workflow_refresh_files();
    }

    fn request_tab_stamps(&mut self) {
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.docs.check_changed();
            return;
        }
        if self.workflow_tabs.coalesce() {
            return;
        }
        let tracked = self.docs.tracked_paths();
        if tracked.is_empty() {
            return;
        }
        let wake = self.docs.waker();
        self.workflow_tabs.start(
            "refresh-tab-stamps",
            move || wake(super::Wake::WorkflowTabs),
            move |_| crate::docs::read_disk_stamps(tracked),
        );
    }

    pub(super) fn workflow_refresh_files(&mut self) {
        if self.ui.tree.root().is_none() {
            self.pending_files_reveal = None;
            return;
        }
        if self.split_runs_inline() || self.args.shot.is_some() {
            self.pending_files_reveal = None;
            if self.ui.tree.refresh() {
                self.redraw();
            }
            return;
        }
        if self.workflow_files.coalesce() {
            return;
        }
        let Some(files) = self.ui.tree.scan() else {
            return;
        };
        let reveal = self.pending_files_reveal.take();
        let wake = self.docs.waker();
        self.workflow_files.start(
            "refresh-files-tree",
            move || wake(super::Wake::WorkflowFiles),
            move |stop| (files.read(stop), reveal),
        );
    }

    pub(super) fn take_workflow_tabs(&mut self) {
        if self.disk_busy() {
            return;
        }
        if let Some((stamps, pending)) = self.workflow_tabs.result() {
            self.docs.apply_disk_stamps(stamps);
            if pending {
                self.request_tab_stamps();
            }
        }
    }

    pub(super) fn take_workflow_files(&mut self) {
        if let Some(((tree, reveal), pending)) = self.workflow_files.result() {
            if let Some(changed) = self.ui.tree.install(tree) {
                let scroll = self.ui.panes.files_scroll;
                if let Some(reveal) = reveal
                    && self.docs.navigation_revision == reveal.navigation
                    && self.docs.active_doc().and_then(|d| d.path.as_ref()) == Some(&reveal.path)
                    && self.ui.panes.files_scroll == reveal.scroll
                {
                    self.scroll_to_active_file(&reveal.path);
                }
                if changed || self.ui.panes.files_scroll != scroll {
                    self.redraw();
                }
            }
            if pending {
                self.workflow_refresh_files();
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
    groups: Vec<(PathBuf, HashSet<PathBuf>)>,
    pub(super) checked_group_texts: Option<Vec<(PathBuf, Vec<u8>)>>,
    checked_group_bytes: usize,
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
    let (file, _) = crate::library_pane::open_regular(path)?;
    Ok((
        crate::docs::file_identity(&file)?,
        windows_change_time(&file)?,
    ))
}

#[cfg(windows)]
fn windows_change_time(file: &std::fs::File) -> io::Result<i64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx,
    };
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
    Ok(info.ChangeTime)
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
        self.groups.push((path.to_owned(), HashSet::new()));
    }

    pub(crate) fn group_entry(&mut self, path: &Path) {
        if let Some((_, entries)) = self.groups.last_mut() {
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

    pub(crate) fn capture_group_text(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if let Some(groups) = &mut self.checked_group_texts {
            self.checked_group_bytes = self.checked_group_bytes.saturating_add(bytes.len());
            if self.checked_group_bytes > 128 * 1024 * 1024 {
                return Err(io::Error::other("the group snapshot exceeded 128 MiB"));
            }
            groups.push((path.to_owned(), bytes.to_vec()));
        }
        Ok(())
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
        self.groups
            .iter()
            .all(|(dir, expected)| Self::group_names_current(dir, expected, budget))
    }

    fn group_names_current(dir: &Path, expected: &HashSet<PathBuf>, budget: &mut usize) -> bool {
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

#[cfg(test)]
mod round12_tests {
    use super::*;
    use crate::app::{
        Wake,
        files_tests::{app, open_now},
    };
    use std::time::{Duration, Instant};

    #[test]
    fn r12_file_notifications_coalesce_while_tab_stamps_bypass_a_stalled_tree() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("open.md");
        std::fs::write(&path, "# Before").unwrap();
        let mut a = app();
        a.ui.tree.set_root(Some(dir.path().to_owned()));
        open_now(&mut a, &path);
        a.split_background_in_test = true;
        let first = a.ui.tree.scan().unwrap();
        let (release, stalled) = mpsc::channel::<()>();
        let (started, entered) = mpsc::channel();
        a.workflow_files.start(
            "stalled-tree-test",
            || {},
            move |stop| {
                started.send(()).unwrap();
                let _ = stalled.recv_timeout(Duration::from_secs(12));
                (first.read(stop), None)
            },
        );
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        std::fs::remove_file(&path).unwrap();
        for _ in 0..20 {
            a.woken(Wake::Files);
        }
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            a.woken(Wake::WorkflowTabs);
            if a.docs.active_doc().is_some_and(|doc| doc.missing) {
                break;
            }
            assert!(Instant::now() < until, "tab status waited behind Files");
            std::thread::yield_now();
        }
        assert!(a.workflow_files.active.is_some() && a.workflow_files.pending);
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while a.workflow_files.active.is_some() {
            a.woken(Wake::WorkflowFiles);
            assert!(
                Instant::now() < until,
                "the one pending refresh was not taken"
            );
            std::thread::yield_now();
        }
        assert!(a.ui.tree.rows().is_empty());
    }

    #[test]
    fn r12_focus_gain_requests_the_files_tree_worker() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        a.ui.tree.set_root(Some(dir.path().to_owned()));
        a.split_background_in_test = true;
        std::fs::write(dir.path().join("recent.md"), "New").unwrap();
        a.on_window_event(winit::event::WindowEvent::Focused(true));
        assert!(a.workflow_files.active.is_some());
        assert!(
            a.ui.tree.rows().is_empty(),
            "the tree read ran on the window"
        );
    }

    #[test]
    fn r12_prompt_save_rechecks_the_user_edited_file_before_replace() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ai-prompts.md");
        std::fs::write(&file, mdedit_core::ai::PROMPTS_TEMPLATE).unwrap();
        let changed = file.clone();
        BEFORE_TEXT_REPLACE.set(Some(Box::new(move || {
            std::fs::write(changed, "# Outside edit\n").unwrap();
        })));
        let result = super::super::ai_events::save_workflow_prompt(
            &file,
            "Leave external changes intact",
            mdedit_core::ai::PromptKind::Rewrite,
        );
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "# Outside edit\n");
    }

    #[test]
    fn r12_prompt_save_rechecks_the_path_after_reading_the_final_revision() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ai-prompts.md");
        std::fs::write(&file, mdedit_core::ai::PROMPTS_TEMPLATE).unwrap();
        let replacement = dir.path().join("replacement.md");
        std::fs::write(&replacement, "# Synced after read\n").unwrap();
        let changed = file.clone();
        BEFORE_TEXT_REPLACE.set(Some(Box::new(move || {
            AFTER_TEXT_READ.set(Some(Box::new(move || {
                std::fs::remove_file(&changed).unwrap();
                std::fs::rename(replacement, changed).unwrap();
            })));
        })));
        let result = super::super::ai_events::save_workflow_prompt(
            &file,
            "Protect the replacement",
            mdedit_core::ai::PromptKind::Rewrite,
        );
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            "# Synced after read\n"
        );
    }

    #[test]
    fn r12_settings_lock_serializes_prompt_and_history_merges_between_processes() {
        let mode = std::env::var("MDEDIT_R12_MERGE_CHILD").ok();
        if let Some(mode) = mode {
            let root = PathBuf::from(std::env::var_os("MDEDIT_R12_MERGE_ROOT").unwrap());
            let (kind, which) = mode.split_once(':').unwrap();
            let first = which == "first";
            let file = root.join(if kind == "prompt" {
                "ai-prompts.md"
            } else {
                "prompt-history.txt"
            });
            std::fs::write(root.join(format!("{kind}-{which}-started")), "").unwrap();
            let signal = root.join(format!("{kind}-{which}"));
            let release = root.join(format!("{kind}-release"));
            BEFORE_TEXT_REPLACE.set(Some(Box::new(move || {
                std::fs::write(signal, "").unwrap();
                if first {
                    let deadline = Instant::now() + Duration::from_secs(10);
                    while !release.exists() {
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
            })));
            if kind == "prompt" {
                super::super::ai_events::save_workflow_prompt(
                    &file,
                    &format!("Unique test instruction {which}"),
                    mdedit_core::ai::PromptKind::Rewrite,
                )
                .unwrap();
            } else if kind == "clear" && which == "second" {
                let mut a = app();
                a.session_path = Some(root.join("settings.ini"));
                a.task_open(crate::task_ui::TaskKind::Parts, Vec::new());
                a.task_history_clear();
                assert!(a.task.as_ref().unwrap().notice.is_none());
            } else {
                super::super::task_history::record_history(
                    &file,
                    crate::task_ui::TaskKind::Parts,
                    if kind == "clear" {
                        "first before clear"
                    } else {
                        which
                    },
                    123,
                )
                .unwrap();
            }
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let spawn = |kind, which| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "app::disk_scan::round12_tests::r12_settings_lock_serializes_prompt_and_history_merges_between_processes"])
                .env("MDEDIT_R12_MERGE_CHILD", format!("{kind}:{which}"))
                .env("MDEDIT_R12_MERGE_ROOT", path)
                .stdout(std::process::Stdio::null())
                .spawn().unwrap()
        };
        for (kind, file) in [
            ("prompt", "ai-prompts.md"),
            ("history", "prompt-history.txt"),
            ("clear", "prompt-history.txt"),
        ] {
            let mut first = spawn(kind, "first");
            let deadline = Instant::now() + Duration::from_secs(8);
            while !path.join(format!("{kind}-first")).exists() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
            let mut second = spawn(kind, "second");
            let deadline = Instant::now() + Duration::from_secs(8);
            while !path.join(format!("{kind}-second-started")).exists() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(350));
            let second_entered = path.join(format!("{kind}-second")).exists();
            std::fs::write(path.join(format!("{kind}-release")), "").unwrap();
            let first_ok = first.wait().unwrap().success();
            let second_ok = second.wait().unwrap().success();
            assert!(
                !second_entered && first_ok && second_ok,
                "{kind} merged without holding its lock"
            );
            let text = std::fs::read_to_string(path.join(file)).unwrap();
            if kind == "clear" {
                let history = mdedit_core::prompt_history::History::parse(&text);
                assert!(history.list(mdedit_core::ai::PromptKind::Parts).is_empty());
            } else {
                assert!(text.contains("first") && text.contains("second"));
            }
        }
    }
}

#[cfg(test)]
mod round13_tests {
    use super::*;
    use crate::app::files_tests::app;
    use std::time::{Duration, Instant};

    #[test]
    fn r13_settings_replacement_reports_a_parent_sync_failure_after_publication() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().canonicalize().unwrap();
        let path = parent.join("ai-prompts.md");
        std::fs::write(&path, "Before").unwrap();
        let expected = text_revision(&path, 1024).unwrap();
        super::super::split_write::SYNC_DIRECTORY_ERROR.with(|failure| {
            *failure.borrow_mut() = Some(parent);
        });
        let result = replace_checked_text(&path, &expected, 1024, "After");
        super::super::split_write::SYNC_DIRECTORY_ERROR.with(|failure| {
            *failure.borrow_mut() = None;
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("could not be synced")
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), "After");
    }

    #[test]
    fn r13_pending_files_rescan_does_not_hide_the_completed_matching_tree() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        a.ui.tree.set_root(Some(dir.path().to_owned()));
        a.split_background_in_test = true;
        let path = dir.path().join("transient.md");
        std::fs::write(&path, "First snapshot").unwrap();
        let scan = a.ui.tree.scan().unwrap();
        let (read, taken) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        a.workflow_files.start(
            "captured-tree",
            || {},
            move |stop| {
                let snapshot = scan.read(stop);
                read.send(()).unwrap();
                let _ = wait.recv_timeout(Duration::from_secs(5));
                (snapshot, None)
            },
        );
        taken.recv_timeout(Duration::from_secs(4)).unwrap();
        std::fs::remove_file(&path).unwrap();
        a.workflow_refresh_files();
        assert!(a.workflow_files.pending);
        release.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(6);
        while a.workflow_files.pending {
            assert!(Instant::now() < until);
            a.take_workflow_files();
            std::thread::yield_now();
        }
        assert!(a.ui.tree.rows().iter().any(|row| row.path == path));
        while a.workflow_files.active.is_some() {
            assert!(Instant::now() < until);
            a.take_workflow_files();
            std::thread::yield_now();
        }
        assert!(a.ui.tree.rows().is_empty());
    }
}

#[cfg(test)]
#[test]
fn r14_tab_stamps_wait_until_write_outcomes_have_been_applied() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("waiting.md");
    std::fs::write(&path, "# Present").unwrap();
    let mut a = super::files_tests::app();
    let tab = super::files_tests::open_now(&mut a, &path);
    std::fs::remove_file(&path).unwrap();
    let (send, result) = mpsc::channel();
    send.send(crate::docs::read_disk_stamps(a.docs.tracked_paths()))
        .unwrap();
    a.workflow_tabs.active = Some(Scan {
        stop: Arc::new(AtomicBool::new(false)),
        result,
    });
    a.move_busy = true;
    a.take_workflow_tabs();
    assert!(!a.docs.tabs[tab].missing);
    assert!(a.workflow_tabs.active.is_some());
    a.move_busy = false;
    a.resume_disk_exit();
    assert!(a.docs.tabs[tab].missing);
}
