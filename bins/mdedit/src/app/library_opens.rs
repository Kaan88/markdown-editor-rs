//! The record of opens of the library's notes, `opened.ini` in the library folder: written by one
//! thread of its own, in the order the opens came, so two opens close together never read the
//! log at once and lose each other's line (review of #53, F11). The thread is started at the
//! first open and drained when the window closes, so the last open is written before the
//! process ends.
//!
//! A file opened before the library was ever read (the pane hidden, a file from the command
//! line) cannot be looked up yet: it waits here, and is written when the library is first read,
//! or, when that never happens, by the thread at the close, which reads the library to look it
//! up (F12). Nothing is read on the launch path for it.
//!
//! A log the writer refuses (an `opened.ini` that is not the library's own, unreadable or too
//! large) is left as it is, and why is said once in the window (review of #53, F16).

use mdshared_app::library;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime};

/// The most opens kept waiting for the library's first read; older ones are dropped.
const UNLISTED_MAX: usize = 64;

/// How long the close waits for the thread to write what it was handed.
pub(super) const DRAIN_WAIT: Duration = Duration::from_secs(2);

enum Job {
    /// The note at this path, as the library lists it, opened at this time; the window is woken
    /// when it cannot be written.
    Record(PathBuf, PathBuf, SystemTime, Option<crate::docs::Waker>),
    /// Files opened before the library was read: the thread reads it and writes the opens of
    /// those it lists.
    Resolve(PathBuf, Vec<(PathBuf, SystemTime)>),
}

/// The writer of the log of opens, and the opens waiting for the library's first read.
#[derive(Default)]
pub(super) struct OpenLog {
    writer_turn: Option<Arc<Mutex<()>>>,
    jobs: Option<mpsc::Sender<Job>>,
    done: Option<mpsc::Receiver<()>>,
    /// Why the log could not be written, as the writer found it, until the window has said so.
    failed: Option<mpsc::Receiver<String>>,
    /// What the window has said already: each reason once.
    said: Vec<String>,
    /// Files opened before the library was read, with when.
    pub(super) unlisted: Vec<(PathBuf, SystemTime)>,
}

impl OpenLog {
    /// Keep this window's opened-log write out of the toolkit's multi-step commits.
    /// Only disk workers wait for this turn. Sibling windows use the toolkit lock.
    pub(super) fn writer_turn(&mut self) -> Arc<Mutex<()>> {
        self.writer_turn
            .get_or_insert_with(Default::default)
            .clone()
    }

    /// Hands the open of `note` (as the library lists it) in the library folder `dir` to the
    /// writer, started now if it is not running. No thread to be had: the open is lost, as it
    /// always was, rather than stall the window.
    pub(super) fn record(
        &mut self,
        dir: PathBuf,
        note: PathBuf,
        when: SystemTime,
        wake: Option<crate::docs::Waker>,
    ) {
        self.send(Job::Record(dir, note, when, wake));
    }

    /// Why the log could not be written, once for each reason: an `opened.ini` that is not the
    /// library's own is left as it is, and the window says why.
    pub(super) fn take_failure(&mut self) -> Option<String> {
        let failed = self.failed.as_ref()?;
        while let Ok(why) = failed.try_recv() {
            if !self.said.contains(&why) {
                self.said.push(why.clone());
                return Some(why);
            }
        }
        None
    }

    /// Keeps the open of `file` until the library is read.
    pub(super) fn wait_for_library(&mut self, file: &Path, when: SystemTime) {
        if self.unlisted.len() >= UNLISTED_MAX {
            self.unlisted.remove(0);
        }
        self.unlisted.push((file.to_path_buf(), when));
    }

    /// Tests: whether the writer's thread was ever started.
    #[cfg(test)]
    pub(super) fn started(&self) -> bool {
        self.failed.is_some()
    }

    #[cfg(test)]
    pub(super) fn hold_shutdown(&mut self) -> mpsc::Sender<()> {
        let (done, wait) = mpsc::channel();
        self.done = Some(wait);
        done
    }

    fn send(&mut self, job: Job) {
        if self.jobs.is_none() {
            let (tx, rx) = mpsc::channel::<Job>();
            let (done_tx, done_rx) = mpsc::channel::<()>();
            let (failed_tx, failed_rx) = mpsc::channel::<String>();
            let turn = self.writer_turn();
            let started = std::thread::Builder::new()
                .name("library-opens".into())
                .spawn(move || {
                    for job in rx {
                        let _turn = turn
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        write(job, &failed_tx);
                    }
                    let _ = done_tx.send(());
                });
            if started.is_err() {
                return;
            }
            self.jobs = Some(tx);
            self.done = Some(done_rx);
            self.failed = Some(failed_rx);
        }
        if let Some(tx) = &self.jobs {
            let _ = tx.send(job);
        }
    }

    /// Writes what is waiting and lets the thread end: the opens waiting for a read of the
    /// library `dir` are handed to it to look up. True when the writer has finished.
    ///
    /// With no library folder on disk there is no library to look an open up in: no thread is
    /// started and nothing is read for it (release review 1.8.0, 6).
    pub(super) fn drain(&mut self, dir: Option<PathBuf>, wait: Duration) -> bool {
        let unlisted = std::mem::take(&mut self.unlisted);
        if let Some(dir) = dir
            && !unlisted.is_empty()
            && dir.is_dir()
        {
            self.send(Job::Resolve(dir, unlisted));
        }
        self.jobs = None;
        self.done
            .take()
            .is_none_or(|done| done.recv_timeout(wait).is_ok())
    }
}

/// One job of the writer. A log that cannot be written loses its opens and nothing else; why is
/// handed to the window when it can be woken to say so.
fn write(job: Job, failed: &mpsc::Sender<String>) {
    let record = |dir: &Path, note: &Path, when| {
        super::library_write::retry_busy(|| {
            library::times::record_open_coordinated(dir, note, when)
        })
        .map_err(super::library_write::library_io_notice)
    };
    match job {
        Job::Record(dir, note, when, wake) => {
            if let Err(why) = record(&dir, &note, when)
                && failed.send(why).is_ok()
                && let Some(wake) = wake
            {
                wake(super::Wake::Library);
            }
        }
        Job::Resolve(dir, files) => {
            let read = crate::library_pane::read_groups(&dir);
            for (file, when) in files {
                if let Some((_, entry)) = library::tree::listing(&read, &file)
                    && let Err(why) = record(&dir, &entry.path, when)
                {
                    let _ = failed.send(why);
                }
            }
        }
    }
}
