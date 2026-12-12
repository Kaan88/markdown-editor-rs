//! What "AI runs…" says beforehand of a run undo will not act on (D-310).
//!
//! Undo trusts only the run records this account signed on this computer
//! (`mdshared_app::runs::standing`). A record from before signing, from an older mdedit or
//! from another PC is `Unsigned`, and one whose signature is not this account's is `Refused`.
//! This module reads the same standing and the same paths the toolkit's undo reads
//! (`runs/seal.rs`: `refusal_of`, `library_files_refusal`, `move_refusal`), so that the list can
//! say it before Undo is pressed. It reads no file but what the toolkit's own path check
//! resolves; the list is marked once, when it is opened, never while it is drawn.
//!
//! The mark is about the signature only. It never says a run will undo: undo has its own
//! reasons to refuse (the original changed, the library unreadable) and says them when asked.

use mdedit_core::runs::{self, Kind, Record, Standing, State};
use std::path::{Path, PathBuf};

/// Why undo will not act on a run, or will act with less reach, as its signature says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The signature is not this account's, or the standing is one this version does not know:
    /// undo does nothing.
    Refused,
    /// An unsigned move: never undone, wherever its files would go.
    UnsignedMove,
    /// Unsigned, and undo would write `PathBuf`, outside the library: refused.
    UnsignedOutside(PathBuf),
    /// Unsigned, and everything undo would write is inside the library: undone, held inside it.
    Unsigned,
}

impl Mark {
    /// Whether undo refuses the run because of the mark.
    pub fn blocks(&self) -> bool {
        !matches!(self, Mark::Unsigned)
    }

    /// The words the run's second line gets.
    pub fn text(&self) -> &'static str {
        match self {
            Mark::Refused => "Made on another computer, or changed since: can\u{2019}t be undone",
            Mark::UnsignedMove => "Made by an older mdedit: a move can\u{2019}t be undone",
            Mark::UnsignedOutside(_) => {
                "Made by an older mdedit, and it reaches outside the library: can\u{2019}t be undone"
            }
            Mark::Unsigned => "Made by an older mdedit: undone inside the library only",
        }
    }
}

/// The mark of `record` read from the library folder `library`, or `None` for a run that is
/// signed, or is undone already (its row says so).
pub fn of(record: &Record, library: &Path) -> Option<Mark> {
    if record.state == State::Undone {
        return None;
    }
    match runs::standing(record) {
        Standing::Signed => None,
        Standing::Refused => Some(Mark::Refused),
        Standing::Unsigned => Some(unsigned(record, library)),
        // A standing this version does not know is read as refused.
        _ => Some(Mark::Refused),
    }
}

fn unsigned(record: &Record, library: &Path) -> Mark {
    if record.kind == Kind::Move {
        return Mark::UnsignedMove;
    }
    match writes(record)
        .into_iter()
        .find(|path| !in_library(library, path))
    {
        Some(path) => Mark::UnsignedOutside(path.to_path_buf()),
        None => Mark::Unsigned,
    }
}

/// The files undo would create or replace, for the kinds that have any (the toolkit's
/// `refusal_of` and `library_files_refusal`). A run of File its parts that listed a new note
/// in the library has its library file asked too, as the toolkit's `check_made` asks it: undo
/// takes that line out again (release review 1.8.0, 14).
fn writes(record: &Record) -> Vec<&Path> {
    let originals = record.originals.iter().map(|o| o.path.as_path());
    let removed = record.removed.iter().map(|r| r.path.as_path());
    let library_files = std::iter::once(record.group.file.as_path())
        .chain(record.added.iter().map(|a| a.file.as_path()))
        .filter(|file| !file.as_os_str().is_empty());
    match record.kind {
        // A rewrite puts the originals back and reads no library file.
        Kind::Rewrite => originals.collect(),
        Kind::Parts => {
            let listed = record.notes.iter().any(|n| !n.line.is_empty());
            originals
                .chain(library_files.filter(move |_| listed))
                .collect()
        }
        Kind::Copies => removed.chain(originals).chain(library_files).collect(),
        _ => library_files.collect(),
    }
}

/// Whether `path` is a file inside the library folder, wherever its links lead: absolute, with
/// no `..`, and below the folder once the disk has resolved both (the toolkit's `in_library`).
fn in_library(library: &Path, path: &Path) -> bool {
    use mdshared_app::paths::{comparable, same_path};
    use std::path::Component;
    if library.as_os_str().is_empty()
        || !library.is_absolute()
        || !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    let (path, library) = (comparable(path), comparable(library));
    let mut parts = path.components();
    let below = library.components().all(|b| {
        parts
            .next()
            .is_some_and(|p| same_path(Path::new(p.as_os_str()), Path::new(b.as_os_str())))
    });
    below && !same_path(&path, &library)
}
