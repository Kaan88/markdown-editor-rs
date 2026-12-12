//! The Recycle Bin as the window uses it (`docs/ai-library-plan.md` 5.4, D-046): the plan card
//! asks whether the source's drive has one, step 8 of a split's write puts the original in it, and
//! undo's removals go to it. The system's bin is `mdshared_ui::platform::recycle`; everything here
//! goes through [`RecycleBin`], so a test, or a shot, is given a bin of its own and the system's
//! is never touched by one.

use crate::platform::BinRefusal;
use mdedit_core::runs;
use std::path::Path;

/// What the window asks of a bin.
pub trait RecycleBin {
    /// Why `path` cannot go in, typed: a drive with no bin, or a bin not available now; `None`
    /// when it can. Undo tells the two apart (review of #51, 2).
    fn bin_refusal(&self, path: &Path) -> Option<BinRefusal>;
    /// Why `path` cannot go in, in the plan card's words; `None` when it can.
    fn refusal(&self, path: &Path) -> Option<String> {
        self.bin_refusal(path).map(|r| r.text())
    }
    /// Puts the file in the bin; `Err` says why it did not go, and it is then where it was.
    fn recycle(&mut self, path: &Path) -> Result<(), String>;
    /// Opens the bin in the file manager; false where that cannot be done.
    fn open(&self) -> bool;
    /// Whether [`RecycleBin::open`] does anything here: the undo question offers the button only
    /// then.
    fn can_open(&self) -> bool;
}

/// The system's Recycle Bin. A test window never has it.
#[cfg_attr(test, allow(dead_code))]
pub struct SystemBin;

impl RecycleBin for SystemBin {
    fn bin_refusal(&self, path: &Path) -> Option<BinRefusal> {
        crate::platform::recycle_refusal(path)
    }

    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        crate::platform::recycle(path)
    }

    fn open(&self) -> bool {
        crate::platform::open_recycle_bin()
    }

    fn can_open(&self) -> bool {
        cfg!(windows)
    }
}

/// What the window holds while its bin is lent out (undo holds the window and the bin at once):
/// a bin that takes nothing.
pub struct Taken;

impl RecycleBin for Taken {
    fn bin_refusal(&self, _path: &Path) -> Option<BinRefusal> {
        Some(BinRefusal::Unavailable("it is in use".to_string()))
    }

    fn recycle(&mut self, _path: &Path) -> Result<(), String> {
        Err("it is in use".to_string())
    }

    fn open(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        false
    }
}

/// The bin a test window has: none at all, as on a drive with no Recycle Bin, so no test can
/// reach the system's.
pub struct NoBin;

impl RecycleBin for NoBin {
    fn bin_refusal(&self, _path: &Path) -> Option<BinRefusal> {
        Some(BinRefusal::NoBin)
    }

    fn recycle(&mut self, _path: &Path) -> Result<(), String> {
        Err("this fixture has no Recycle Bin".to_string())
    }

    fn open(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        false
    }
}

/// A test's own bin: a folder the files are moved into, the calls it was given, and what it
/// says about a drive or a file when told to.
#[cfg(test)]
pub struct FolderBin {
    pub into: std::path::PathBuf,
    pub calls: std::rc::Rc<std::cell::RefCell<Vec<std::path::PathBuf>>>,
    pub refusal: Option<BinRefusal>,
    pub refuse: Option<String>,
}

#[cfg(test)]
impl FolderBin {
    pub fn new(into: &Path) -> FolderBin {
        std::fs::create_dir_all(into).expect("the test's bin");
        FolderBin {
            into: into.to_path_buf(),
            calls: Default::default(),
            refusal: None,
            refuse: None,
        }
    }

    /// Where `path` is once it is in this bin.
    pub fn held(into: &Path, path: &Path) -> std::path::PathBuf {
        into.join(path.file_name().unwrap_or_default())
    }
}

#[cfg(test)]
impl RecycleBin for FolderBin {
    fn bin_refusal(&self, _path: &Path) -> Option<BinRefusal> {
        self.refusal.clone()
    }

    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.calls.borrow_mut().push(path.to_path_buf());
        if let Some(why) = &self.refuse {
            return Err(why.clone());
        }
        std::fs::rename(path, FolderBin::held(&self.into, path)).map_err(|e| e.to_string())
    }

    fn open(&self) -> bool {
        false
    }

    fn can_open(&self) -> bool {
        true
    }
}

/// Step 8's bin: the window's, as `runs` asks for one.
pub struct Through<'a>(pub &'a mut dyn RecycleBin);

impl runs::Bin for Through<'_> {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        self.0.recycle(path)
    }
}

/// Undo's bin (4.5, rule 3; D-071): the Recycle Bin where the file's drive has one. Where the
/// drive has none it says so ([`removes_for_good_at`](runs::Bin::removes_for_good_at)), and undo
/// removes the file itself, through the handle it checked the bytes by, which is what undo did
/// before the bin was built and all such a drive offers. It never deletes by path: a bin that is
/// only not available now, or that refuses a file, keeps it, the report says why, and the run
/// stays to be undone again (review of #51, 2).
pub struct ForUndo<'a> {
    bin: &'a mut dyn RecycleBin,
    permanent: &'a [std::path::PathBuf],
}

impl<'a> ForUndo<'a> {
    pub fn with_approval(bin: &'a mut dyn RecycleBin, permanent: &'a [std::path::PathBuf]) -> Self {
        Self { bin, permanent }
    }
}

impl runs::Bin for ForUndo<'_> {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        if let Some(why) = self.bin.bin_refusal(path) {
            return Err(why.text());
        }
        self.bin.recycle(path)
    }

    fn removes_for_good_at(&self, path: &Path) -> bool {
        self.bin.bin_refusal(path) == Some(BinRefusal::NoBin)
            && self
                .permanent
                .iter()
                .any(|p| mdshared_app::paths::same_path(p, path))
    }

    /// Every file this bin takes can be taken back: it hands a file to the Recycle Bin or
    /// refuses it, and never deletes one (`recycle` above). Said so that the undo of a run
    /// from before records were signed (a pre-1.8.0 run) recycles its notes in a group's
    /// folder outside the library folder too, as it did then, rather than keep them for want
    /// of this word (release review 1.8.0, 14).
    fn recoverable(&self) -> bool {
        true
    }
}

/// Why undo keeps a note a tab holds with changes not saved.
pub const UNSAVED: &str =
    "it is open in a tab with changes not saved: save or close it, then Undo again";

/// Undo's bin, holding back the notes tabs hold with changes not saved: such a note is kept and
/// listed apart, and the run stays to be undone again once the tab is saved or closed (audit 3
/// C6, audit 4 F5b). The file on disk matches the record, so nothing else would keep it. A tab
/// is matched by the file it holds, through any spelling of its path: a link or a junction on
/// the way is followed (review of #51, 10).
pub struct SparingUnsaved<'a> {
    pub unsaved: &'a [std::path::PathBuf],
    pub bin: &'a mut dyn runs::Bin,
}

impl SparingUnsaved<'_> {
    fn holds(&self, path: &Path) -> bool {
        self.unsaved.iter().any(|p| same_file(p, path))
    }
}

/// Whether `a` and `b` name one file: the same spelling, or the same file once links and `..`
/// are resolved, as File its parts compares tabs (`parts_file_free`).
pub fn same_file(a: &Path, b: &Path) -> bool {
    use mdshared_app::paths::{canonical_or_absolute, same_path};
    crate::library_pane::same_note(a, b)
        || same_path(&canonical_or_absolute(a), &canonical_or_absolute(b))
}

impl runs::Bin for SparingUnsaved<'_> {
    fn recycle(&mut self, path: &Path) -> Result<(), String> {
        if self.holds(path) {
            return Err(UNSAVED.to_string());
        }
        self.bin.recycle(path)
    }

    /// The bin it wraps says whether a file would go for good: without this the default
    /// (`removes_for_good()`, false) would hide that answer (review of #51, 2).
    fn removes_for_good_at(&self, path: &Path) -> bool {
        self.bin.removes_for_good_at(path)
    }

    /// The bin it wraps says whether what it takes can be taken back.
    fn recoverable(&self) -> bool {
        self.bin.recoverable()
    }

    /// A note a tab holds with changes not saved is not written by undo either (Fable's review
    /// of C2, 3): the tab's next save would put back what undo took away.
    fn may_write(&mut self, path: &Path) -> Result<(), String> {
        if self.holds(path) {
            return Err(UNSAVED.to_string());
        }
        self.bin.may_write(path)
    }
}
