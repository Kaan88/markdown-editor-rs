//! The window and its event loop, modelled on the viewer's `bins/mdv-app/src/app.rs`: a frameless
//! window, regions with signatures, damage-only present, a hidden first frame, timers only for
//! pending work. Also `--shot`.
//!
//! **Frames.** The window is five regions (title row, command bar, Files, text, status) plus
//! overlays (menus, dialogs, toast, tooltip). Each region has a signature: a hash of everything it
//! shows. A frame redraws only the regions whose signature changed, redraws overlays together with
//! every region under them, and sends only the redrawn rectangles to the screen. A caret blink or a
//! caret move that changes nothing else repaints only the line bands involved.
//!
//! **Idle.** The loop waits for events; it wakes on a timer only for something pending (caret
//! blink while the window has focus, a tooltip delay, the toast expiring, drag auto-scroll, saving
//! the window size after a resize, `--exit-after-ms`).

use crate::args::{Args, ShotDialog, ShotMenu};
use crate::chrome::{self, Ctx};
use crate::commands::CommandId as C;
use crate::commands::strings;
use crate::docs::{DocState, Docs, EditOp, Waker};
use crate::keys::Mods;
use crate::minimap;
use crate::overlays::{self, Bubble};
use crate::panes;
use crate::platform;
use crate::session::{Session, ThemeChoice, Unsaved};
use crate::status;
use crate::trace::{FrameTimes, Trace, summary};
use crate::ui::{
    Act, After, Areas, BarField, Dialog, DialogKind, Drag, Hit, PANE_MAX, PANE_MIN, PopupKind,
    REGIONS, Region, Scroller, Ui,
};
use crate::view::{self, DrawState, View, metrics};
use mdedit_highlight::{DocId, HighlightService};
use mdshared_app::paths::canonical_or_absolute;
use mdshared_app::sister::Request;
use mdshared_app::watch::FileWatcher;
use mdshared_text::Bitmap;
use mdshared_ui::corners::Corners;
use mdshared_ui::gfx::{Gfx, Painter, Rect};
use mdshared_ui::overlay::{RichToast, ShortcutTip, Toast};
use mdshared_ui::theme::{self, Palette};
use std::hash::{Hash, Hasher};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{
    CursorIcon, ResizeDirection, Theme as WinTheme, Window, WindowId, WindowLevel,
};

#[cfg(test)]
mod access_tests;
mod ai_events;
#[cfg(test)]
mod ai_kept_tests;
#[cfg(test)]
mod ai_tests;
mod bars;
#[cfg(test)]
mod bars_tests;
mod commands;
mod compare_events;
mod completion;
mod crash;
#[cfg(test)]
mod undo_button_tests;
#[cfg(test)]
mod undo_rules_tests;
pub use crash::crash_dir_of_this_launch;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod format_tests;
#[cfg(test)]
mod frost_tests;
mod handoff;
#[cfg(test)]
mod ime_tests;
mod import_ai;
#[cfg(test)]
mod import_ai_tests;
#[cfg(test)]
mod import_tests;
mod importing;
mod input;
#[cfg(test)]
mod language_tests;
mod library;
#[cfg(test)]
mod library_ai_tests;
mod library_drag;
#[cfg(test)]
mod library_drag_tests;
#[cfg(test)]
mod library_keys_tests;
#[cfg(test)]
mod library_leak_tests;
mod library_opens;
mod library_order_demo;
#[cfg(test)]
mod library_order_tests;
#[cfg(test)]
mod library_pane_tests;
#[cfg(test)]
mod library_review_tests;
#[cfg(test)]
mod library_tests;
mod library_write;
#[cfg(test)]
mod library_write_tests;
#[cfg(test)]
mod menu_glass_tests;
#[cfg(test)]
mod menu_join_tests;
#[cfg(test)]
mod menu_key_tests;
#[cfg(test)]
mod menu_review_tests;
#[cfg(test)]
mod menu_rows_tests;
pub(crate) mod modal;
#[cfg(test)]
mod motion_tests;
mod moving;
pub(crate) use moving::MoveUndoReview;
#[cfg(test)]
mod moving_tests;
mod note;
#[cfg(test)]
mod note_tests;
mod notes_demo;
mod notes_plan;
#[cfg(test)]
mod notes_plan_tests;
mod notes_run;
#[cfg(test)]
mod notes_run_tests;
mod notes_write;
#[cfg(test)]
mod notes_write_tests;
mod palette_events;
mod pane_keys;
mod parts_review;
mod plan;
#[cfg(test)]
mod plan_tests;
mod plan_write;
#[cfg(test)]
mod plan_write_tests;
mod preview;
#[cfg(test)]
mod recycle_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod run_standing_tests;
#[cfg(test)]
mod theme_tests;
#[cfg(test)]
mod toolkit_routes_tests;
mod visual;
mod window_restore;
pub(crate) use preview::previewable;
pub(crate) mod disk_scan;
#[cfg(test)]
mod issues_tests;
#[cfg(test)]
mod pin_tests;
mod replace_files;
mod sent_card;
#[cfg(test)]
mod sent_card_tests;
#[cfg(test)]
mod settings_review_tests;
mod split_ai;
#[cfg(test)]
mod split_ai_tests;
mod split_write;
mod task;
#[cfg(test)]
mod task_ahead_tests;
#[cfg(test)]
mod task_examples_tests;
mod task_fields;
mod task_history;
#[cfg(test)]
mod task_history_tests;
#[cfg(test)]
mod task_names_tests;
#[cfg(test)]
mod task_tests;
#[cfg(test)]
mod task_tip_tests;
#[cfg(test)]
mod widget_pixels_tests;

const AUTOSCROLL_TICK: Duration = Duration::from_millis(16);
const SIZE_SAVE_DELAY: Duration = Duration::from_millis(800);
/// The hidden first frame waits for the active load until this long after launch.
const LOAD_WAIT: Duration = Duration::from_millis(400);
/// And for the first screen's colours until this long after launch.
const COLOUR_WAIT: Duration = Duration::from_millis(80);
/// `--run` waits this long after the first frame, for the window to be on a screen.
const RUN_DELAY: Duration = Duration::from_millis(500);
/// `--shot` waits this long for colours.
const SHOT_COLOUR_WAIT: Duration = Duration::from_secs(10);
/// Pane wheel step, logical px per notch.
const PANE_WHEEL: f32 = 90.0;
/// Pointer travel that still counts as the same spot for a double click.
const CLICK_SLOP: f32 = 4.0;
/// How wide the east resize band stays over a vertical scrollbar at the right edge, in logical px.
const SCROLLBAR_EDGE: f32 = 3.0;

/// Wakes the loop from other threads; the data travels on channels.
#[derive(Debug)]
pub enum Wake {
    /// The single-instance listener queued requests.
    Instance,
    /// macOS asked the application to open files (Finder, Open With, the Dock icon).
    Open(Vec<PathBuf>),
    /// An item of the macOS menu bar the application answers.
    Menu(mdshared_ui::menu_bar::AppCommand),
    /// The viewer that a preview was following is gone.
    Link,
    /// The preview pane has an answer.
    Preview,
    /// The AI engine sent something.
    Ai,
    /// The file watcher saw a change.
    Files,
    /// A load made progress or finished.
    Loaded,
    /// A search finished.
    Found,
    /// The folder "Add a folder to the library…" is reading on its own thread is done: the pass
    /// after this opens its plan.
    Import,
    /// The AI task window's folder is walked and read on its own thread: the pass after this adds
    /// its files.
    Task,
    /// The search of a folder has matches or finished.
    Results,
    /// The library read on its own thread has finished: the pass after this takes its result.
    Library,
    /// A group's move plan or its picture ownership check is ready.
    MoveNotes,
    #[cfg(target_os = "macos")]
    ClipboardImage,
    LibraryDeleteChecked,
    SplitWritten,
    UndoChecked,
    WorkflowRead,
    HistoryReady,
    WorkflowTabs,
    WorkflowFiles,
    SplitPrepared,
    /// The function list of a document is made.
    Outline,
    /// The system's wish for less motion changed.
    Motion,
    /// The palette's list of the folder's files, or of a document's symbols, is made.
    Palette,
    /// The comparison of two files is made.
    Compare,
    /// The highlight worker queued colours.
    Highlight,
    /// An updater thread has an answer.
    Update(crate::updater::Answer),
    /// The system's high contrast, read on its own thread when the window gained the focus.
    HighContrast(bool),
    /// The AI task window's native picker answered or was cancelled.
    TaskFiles(u64, Vec<PathBuf>),
    /// A file dialog (off Windows they run on a helper thread) was answered or cancelled.
    #[cfg(not(windows))]
    Dialog(Picked),
}

/// The result of a file dialog, posted from its helper thread and handled on the UI thread where
/// the blocking call used to return.
#[cfg(not(windows))]
#[derive(Debug)]
pub enum Picked {
    Files(Vec<PathBuf>),
    Folder(Option<PathBuf>),
    /// The file to compare the active one with.
    CompareFile(DocId, u64, Vec<PathBuf>),
    /// The file a note of the notes library was found at (the note it is for goes with it), and
    /// the folder chosen for it.
    LibraryFile(crate::library_pane::Moving, Vec<PathBuf>),
    LibraryFolder(Option<PathBuf>),
    /// A text file to make a Markdown note from (5.8), and the group's library file it is for.
    NoteFile(PathBuf, Vec<PathBuf>),
    /// The folder "Add a folder to the library…" was pointed at.
    ImportFolder(Option<PathBuf>),
    MoveReturnFolder(PathBuf, u64, Option<PathBuf>),
    /// The folder chosen for a group's notes, and the library file it is for.
    GroupHome(PathBuf, Option<PathBuf>),
    /// Save as for document `doc`; `after` is what waits for the save (`After::Nothing` for the
    /// plain command).
    Save {
        doc: DocId,
        to: Option<PathBuf>,
        after: After,
    },
}

/// A minimap's window and band for a document laid out as `g`, in the column `rect`.
fn make_plan(r: &mut crate::docs::Ready, g: &view::Geom, rect: Rect, scale: f32) -> minimap::Plan {
    let scene = view::map_scene(r, g);
    let col_h = (rect.bottom() * scale).round() as i32 - (rect.y * scale).round() as i32;
    let px = minimap::Px::new(scale);
    minimap::Plan::with_range(
        scene.rows,
        scene.first,
        scene.span,
        scene.range,
        px.row_h(),
        col_h,
    )
}

/// How long after a failed write the session is written again.
const SESSION_RETRY: Duration = Duration::from_secs(5);

fn sig<T: Hash>(t: T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// The part of the window a popup menu may use: all of it below the title row, so that the
/// caption buttons stay uncovered; a menu taller than this scrolls.
fn menu_room(title: Rect, w: f32, h: f32) -> Rect {
    let top = title.bottom();
    Rect::new(0.0, top, w, h - top)
}

fn bits(r: Option<Rect>) -> Option<(u32, u32, u32, u32)> {
    r.map(|r| (r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits()))
}

/// What the parts card last drew: its tick, a rename's caret and edit menu, and whether a part's
/// row menu was open.
type PartsFrame = (u64, Option<(bool, Option<Rect>)>, bool);

#[cfg(target_os = "macos")]
type ClipboardImage = (
    disk_scan::Scan<Option<Vec<u8>>>,
    disk_scan::WindowOrigin,
    Box<dyn FnOnce(&mut App, Vec<u8>)>,
);

struct App {
    started: Instant,
    args: Args,
    trace: Trace,
    docs: Docs,
    ui: Ui,
    view: View,
    service: Option<HighlightService>,
    /// The document the service was last asked to colour.
    service_doc: Option<DocId>,
    service_dark: Option<bool>,
    window: Option<Rc<Window>>,
    /// Where the window was before "Preview side by side" put it on the left half, while it is
    /// still there.
    tiling: mdshared_ui::place::Tiling,
    /// The exit has saved the window's size.
    size_saved: bool,
    /// The window's drop shadow (Linux: KWin's protocol, or the client-drawn margin where the
    /// compositor has none); `None` elsewhere. With the margin, `size` is the CONTENT size (the
    /// surface minus the margin on every side) and `present` puts the content inside the surface.
    /// Dropping it would remove the KWin shadow, so it lives as long as the window.
    shadow: Option<mdshared_ui::shadow::Shadow>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    /// The "Window backdrop" setting at work (Windows 11): idle unless the setting is on.
    frost: crate::frost::Frost,
    /// The animator, and whether anything moves.
    pub(crate) motion: crate::motion::Motion,
    incoming: Option<Receiver<Request>>,
    /// When the viewer is next told the caret's line, if an update is held back.
    link_due: Option<Instant>,
    /// The preview pane, while it is open (src/preview_pane.rs).
    pub(crate) preview: Option<crate::preview_pane::Pane>,
    /// Visual editing (Ctrl+E): the document shown as its page, one block at a time edited in
    /// place (src/app/visual.rs).
    pub(crate) visual: Option<visual::Visual>,
    /// The installed mdview, as last looked for; `None` before the first look.
    viewer_path: Option<Option<PathBuf>>,
    /// What the crash report says mdedit was doing, as last set.
    crash_key: crash::CrashKey,
    watcher: Option<FileWatcher>,
    session_path: Option<PathBuf>,
    /// The settings file `MDEDIT_SETTINGS` named for a `--no-session` build: the one thing such a
    /// window may read settings beside, and its library with them. `None` otherwise.
    settings_override: Option<PathBuf>,
    /// Write the session on exit (not in `--shot`).
    save: bool,
    session: Session,
    screen: Bitmap,
    /// The format bar's state for this frame (`None`: not shown), worked out once per frame.
    format: Option<crate::format_bar::State>,
    gfx: Gfx,
    pal: Palette,
    /// The theme control choice baked into the last drawing, independent of the palette.
    drawn_theme_choice: ThemeChoice,
    system_dark: bool,
    /// The theme came from `--light` / `--dark` and the user has not picked one since: the
    /// session keeps the theme it had.
    theme_from_args: bool,
    scale: f32,
    /// Device px.
    size: (u32, u32),
    maximized: bool,
    /// The rectangle last given to the snap-layouts flyout, in device px; `None` when it was
    /// withdrawn. Only to skip the call when nothing changed.
    snap_sent: Option<Option<(i32, i32, i32, i32)>>,
    focused: bool,
    areas: Areas,
    hits: [Vec<(Hit, Rect)>; 10],
    overlay_hits: Vec<(Hit, Rect)>,
    sigs: [u64; 10],
    /// The minimap's window and band as of the last frame, the lines of its window, and its
    /// drawing.
    /// One of each for the pane with the keyboard and for the second pane.
    map_plan: [Option<minimap::Plan>; 2],
    map_lines: [Option<std::ops::Range<usize>>; 2],
    map_cache: [minimap::Cache; 2],
    caret_sig: u64,
    /// The caret's line at the last text repaint.
    caret_line: Option<usize>,
    overlay_sig: u64,
    /// The last painted filing review: tick and rename caret (None when not renaming).
    /// The review card's last frame.
    parts_frame: Option<PartsFrame>,
    overlay_bounds: Vec<Rect>,
    /// Overlays in the last composition; a closing overlay must never survive in a theme copy.
    painted_overlays: (u16, [Option<u64>; 8]),
    /// Redraw everything next frame (size, scale or theme changed).
    full: bool,
    wants_frame: bool,
    /// A redraw this app asked for is on its way; one without it comes from the system.
    requested: bool,
    expose: bool,
    first: bool,
    /// Paint passes, including headless shots. A layout-only pass is not a frame.
    frames: u64,
    exit: bool,
    /// The file to start once the window is closed: set by a Restart that was carried out.
    restart: Option<PathBuf>,
    mods: Mods,
    /// The key being handled is the system's auto-repeat of a key held down: a review's Apply
    /// and Copy result take only a key's own press (review of #54, 7).
    key_repeat: bool,
    /// macOS: the left press held now was made with the Control key, which a Mac takes for a
    /// right click; its release is not a left release.
    control_click: bool,
    /// How the system's high contrast is read (`platform::system_high_contrast`; a test puts a
    /// slow one here), and whether a read is out on its thread (`ask_high_contrast`).
    high_contrast_read: fn() -> bool,
    high_contrast_asking: Arc<std::sync::atomic::AtomicBool>,
    /// A trackpad pinch on its way to the next zoom step.
    pinch: mdshared_ui::window::PinchZoom,
    /// The mouse in the bar's focused box: clicks, drags and the scroll past its ends
    /// (`field_hit`).
    field_pointer: mdshared_ui::textfield::Pointer,
    cursor: CursorIcon,
    last_title: String,
    /// The close button's unsaved-changes dot as last set (macOS).
    last_edited: bool,
    last_active: Option<PathBuf>,
    toast_until: Option<Instant>,
    size_save_due: Option<Instant>,
    /// A file dialog owns input until its answer is dispatched.
    dialog_busy: bool,
    exit_due: Option<Instant>,
    /// Recovery copies of unsaved documents, and when the next one is due.
    recovery: crate::recovery::Recovery,
    recover_due: Option<Instant>,
    /// When the results panel next looks at the tabs whose matches it lists.
    results_due: Option<Instant>,
    /// `--run`: when its command runs.
    run_due: Option<Instant>,
    /// `--scroll-steps`: steps left, the direction, and the frame times taken.
    steps: Option<u32>,
    step_down: bool,
    step_times: Vec<FrameTimes>,
    macros: crate::macros::Macros,
    /// The command palette: empty until it is first opened.
    palette: crate::palette::Host,
    /// AI rewriting: the engine once started, a run, its panels and its bar.
    ai: crate::ai::Ai,
    /// The plan screen (a plan of notes to read and change), and the plan Escape kept.
    plan: Option<crate::plan_ui::PlanScreen>,
    plan_parked: Option<crate::plan_ui::PlanScreen>,
    /// The plan screen while the split panel ("Ask the AI…") is in front of it (5.2).
    plan_behind: Option<crate::plan_ui::PlanScreen>,
    /// What Settings' pages were made with (D-311): the library folder held, and Edit… for the
    /// saved prompts held (`settings_holds`).
    settings_held: (bool, bool),
    /// The last split asked of the AI, for "Run again".
    split_last: Option<crate::ai::Spec>,
    /// The AI task window over files (5.6), and the copy "Show what is sent" parked.
    task: Option<crate::task_ui::TaskScreen>,
    task_parked: Option<crate::task_ui::TaskScreen>,
    /// A folder dropped on the task window, walked and read on its own thread (D-248).
    task_job: Option<mdshared_app::job::Job<task::TaskAdd>>,
    /// A walked folder set of more than ASK_FILES files, waiting for its question; nothing of
    /// it has been read (D-250).
    task_held: Option<task::TaskHeld>,
    /// A set the question said yes to while a read still ran: its probes wait for that read to
    /// end, so a read is never overwritten (D-251).
    task_answer: Option<task::TaskHeld>,
    /// The running read was started while the question stood, and the question was declined
    /// while it ran: its result is dropped (D-251).
    task_fold: bool,
    task_declined: bool,
    /// A probe job of the question's files runs: the window's main button waits for them to be
    /// in (D-252).
    task_probing: bool,
    /// Folder paths waiting for the read that runs to finish, and the drop being gathered: one
    /// read at a time, so no drop is lost and one question covers them all (D-250).
    task_queue: Vec<PathBuf>,
    task_after_decline: Vec<PathBuf>,
    task_batch: Vec<PathBuf>,
    /// The file whose split plan is open from the task window.
    task_plan: Option<usize>,
    /// A rewrite run's record, made when its first file is written.
    task_record: Option<(PathBuf, mdedit_core::runs::Record)>,
    task_rewrite_retry: Option<task::RewriteRetry>,
    task_detached_record: Option<(crate::ai::FileReview, PathBuf, mdedit_core::runs::Record)>,
    task_rewrite_closes: Vec<task::RewriteClose>,
    /// The last task window's id ([`crate::task_ui::TaskScreen::id`]).
    task_seq: u64,
    /// Files the task window's run rewrote, over every record it took (a run whose originals
    /// pass one record's size goes on in another, audit 4 B2).
    task_rewritten: usize,
    /// What the task window has sent, for the record.
    task_sent: mdedit_core::runs::Sent,
    /// Write notes' plan card over the task window (phase V4), kept while the window is in front.
    notes_plan: Option<crate::notes_plan_ui::NotesPlan>,
    parts_review: Option<Box<crate::parts_ui::Review>>,
    /// The Recycle Bin (5.4): the system's, or in a test a bin of the test's own, so no test can
    /// reach the system's.
    recycle: Box<dyn crate::recycle::RecycleBin>,
    /// A picture of the preview opened whole, over everything (D-345).
    picture: Option<crate::picture_view::PictureView>,
    /// The number the next opened picture takes.
    picture_serial: u64,
    /// The left release paired with a press that dismissed the picture belongs to it too.
    picture_eats_left_release: bool,
    /// "Move the notes…": the card of a move's plan, while it is open.
    mover: Option<crate::move_ui::MoveCard>,
    move_job: Option<disk_scan::Scan<moving::MoveWork>>,
    move_worker: disk_scan::Worker,
    #[cfg(test)]
    move_wait_in_test: bool,
    #[cfg(target_os = "macos")]
    clipboard_image: Option<ClipboardImage>,
    #[cfg(target_os = "macos")]
    clipboard_worker: disk_scan::Worker,
    move_busy: bool,
    move_progress: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    move_revision: Option<std::sync::Arc<disk_scan::Revisions>>,
    delete_job: Option<disk_scan::Scan<library_write::DeleteResult>>,
    delete_worker: disk_scan::Worker,
    delete_busy: bool,
    split_job: Option<disk_scan::Scan<plan_write::SplitWork>>,
    split_worker: disk_scan::Worker,
    split_write_origin: Option<disk_scan::WindowOrigin>,
    split_preview_origin: Option<disk_scan::WindowOrigin>,
    history_worker: disk_scan::HistoryWorker,
    replace_origin: Option<(disk_scan::WindowOrigin, u64, u64)>,
    history_exit_waiting: bool,
    history_exit_due: Option<Instant>,
    history_exit_bypass: bool,
    prompt_read_sequence: u64,
    prompt_cache_revision: u64,
    history_save_error: Option<String>,
    history_generation: u64,
    workflow_reads: Vec<(disk_scan::ReadLane, disk_scan::Scan<disk_scan::WindowRead>)>,
    runs_generation: u64,
    workflow_tabs: disk_scan::Refresh<Vec<crate::docs::DiskStamp>>,
    workflow_files: disk_scan::Refresh<disk_scan::FilesUpdate>,
    pending_files_reveal: Option<disk_scan::FilesReveal>,
    undo_check: Option<disk_scan::Scan<plan_write::PreparedUndo>>,
    undo_check_worker: disk_scan::Worker,
    split_preview: Option<disk_scan::Scan<plan::SplitPreview>>,
    split_preview_worker: disk_scan::Worker,
    split_found: Option<plan::SplitFoundRef>,
    split_edit: Option<plan::PlanEdit>,
    split_relink: plan::Relink,
    #[cfg(test)]
    split_background_in_test: bool,
    disk_exit: Option<After>,
    disk_timed_exit: bool,
    /// "A Markdown note from a file…": the card while it is open (5.8).
    note: Option<crate::note_ui::NoteCard>,
    /// "Add a folder to the library…" (5.7): the card of an import, and the folder a walk is
    /// reading on its own thread.
    importer: Option<crate::import_ui::ImportCard>,
    import_job: Option<mdshared_app::job::Job<Result<importing::PreparedImport, String>>>,
    import_origin: Option<disk_scan::WindowOrigin>,
    import_dir: Option<PathBuf>,
    /// The library being read again on its own thread after a library file was saved, with at
    /// most one running at a time. The rows on screen stay until the result is taken.
    library_read_revision: u64,
    library_job: Option<mdshared_app::job::Job<disk_scan::LibraryPoll>>,
    /// The notes' times read on a thread after a read on the event loop, which takes none
    /// (`library_times_start`): the folder they are of, and the times.
    library_times_job: Option<mdshared_app::job::Job<Option<library::TimesRead>>>,
    /// The writer of the library's log of opens, and the opens waiting for its first read.
    library_opens: library_opens::OpenLog,
    /// `--type-steps`: keystrokes left and typed, each one's time from keystroke to pixels (ms),
    /// and the part of it spent in the edit itself.
    type_steps: Option<u32>,
    type_count: usize,
    type_times: Vec<f64>,
    type_edit_ms: f64,
    /// When the find marks are searched for again after an edit.
    find_due: Option<Instant>,
    /// Two files compared side by side; `None` unless a comparison is on.
    compare: Option<crate::compare::Compare>,
    /// The two files of `--compare`, to be compared once both are read.
    compare_wait: Option<(DocId, DocId)>,
    /// Loading and colouring have gone idle once; `--trace` printed the idle figures.
    settled: bool,
    load_traced: bool,
    colours_traced: bool,
    /// Touchpad deltas below one line or advance, kept until they add up.
    wheel_rest: (f64, f64),
    /// The session state last written (`session_sig`); a change is written at the next pass of
    /// the loop, so an ended process (shutdown, Task Manager) loses nothing.
    saved_sig: u64,
    /// The session could not be written: when to try again.
    session_retry: Option<Instant>,
    /// While an AI rewrite runs: when the status bar's strip moves next.
    ai_tick: Option<Instant>,
    /// `--goto`, `--select`, `--find`, `--scroll` or `--hscroll` wait for this document to be
    /// ready in a windowed run.
    positions_for: Option<DocId>,
    /// Word completion and snippets; empty until first used.
    completion: completion::State,
}

impl App {
    /// Initializes input for the first frame, including windows that receive no focus event.
    fn start_window_input(
        &mut self,
        has_focus: bool,
        now: Instant,
        blink: impl FnOnce() -> Option<Duration>,
    ) {
        self.focused = has_focus;
        self.ui.caret_on = true;
        self.ui.caret_due = has_focus
            .then(blink)
            .flatten()
            .map(|interval| now + interval);
    }

    /// Brings the shadow in line with the window's scale, focus and the margin in force (0 when
    /// maximized, fullscreen or tiled); cheap (returns at once when none changed) and nothing
    /// without a shadow. `focused` is the new focus when the event says it, otherwise the window's
    /// own. A change of the look is drawn by the next `present` (the margin is repainted for two
    /// frames); it also forces a present even if the content has nothing to redraw.
    fn update_shadow(&mut self, focused: Option<bool>) {
        let mut changed = false;
        if let (Some(shadow), Some(w)) = (self.shadow.as_mut(), self.window.as_ref()) {
            let active = focused.unwrap_or_else(|| w.has_focus());
            changed = shadow.update(w, w.scale_factor(), active);
        }
        if changed {
            self.expose = true;
            self.wants_frame = true;
        }
    }

    /// The content size inside a surface of `w` x `h` device px: the whole of it without a margin.
    fn content_size(&self, w: u32, h: u32) -> (u32, u32) {
        let (w, h) = match &self.shadow {
            Some(s) => s.content_size(w, h),
            None => (w, h),
        };
        (w.max(1), h.max(1))
    }

    fn new(
        args: Args,
        docs: Docs,
        trace: Trace,
        session_path: Option<PathBuf>,
        session: Session,
        settings_override: Option<PathBuf>,
    ) -> App {
        let system_dark = platform::system_is_dark();
        App {
            started: trace.started,
            steps: args.scroll_steps,
            type_steps: args.type_steps,
            type_count: 0,
            type_times: Vec::new(),
            type_edit_ms: 0.0,
            find_due: None,
            compare: None,
            compare_wait: None,
            theme_from_args: args.dark.is_some(),
            save: args.shot.is_none(),
            motion: crate::motion::Motion::new(crate::motion::still_for(&args) || cfg!(test)),
            args,
            trace,
            docs,
            ui: Ui::new(),
            view: View::new(),
            service: None,
            service_doc: None,
            service_dark: None,
            window: None,
            tiling: Default::default(),
            size_saved: false,
            shadow: None,
            surface: None,
            frost: crate::frost::Frost::default(),
            incoming: None,
            link_due: None,
            preview: None,
            visual: None,
            viewer_path: None,
            crash_key: Default::default(),
            watcher: None,
            session_path,
            settings_override,
            session,
            screen: Bitmap::new(1, 1),
            format: None,
            gfx: Gfx::new(),
            pal: theme::LIGHT,
            drawn_theme_choice: ThemeChoice::System,
            system_dark,
            scale: 1.0,
            size: (1, 1),
            maximized: false,
            snap_sent: None,
            focused: true,
            areas: Areas::default(),
            hits: Default::default(),
            overlay_hits: Vec::new(),
            sigs: [0; 10],
            map_plan: [None; 2],
            map_lines: [None, None],
            map_cache: Default::default(),
            caret_sig: 0,
            caret_line: None,
            overlay_sig: 0,
            parts_frame: None,
            overlay_bounds: Vec::new(),
            painted_overlays: Default::default(),
            full: true,
            wants_frame: true,
            requested: false,
            expose: false,
            first: true,
            frames: 0,
            exit: false,
            restart: None,
            mods: Mods::default(),
            key_repeat: false,
            control_click: false,
            high_contrast_read: mdshared_ui::platform::system_high_contrast,
            high_contrast_asking: Default::default(),
            pinch: Default::default(),
            field_pointer: mdshared_ui::textfield::Pointer::new(
                platform::double_click_time(),
                (CLICK_SLOP, CLICK_SLOP),
            ),
            cursor: CursorIcon::Default,
            last_title: String::new(),
            last_edited: false,
            last_active: None,
            toast_until: None,
            size_save_due: None,
            dialog_busy: false,
            exit_due: None,
            recovery: crate::recovery::Recovery::off(),
            recover_due: None,
            results_due: None,
            run_due: None,
            step_down: true,
            step_times: Vec::new(),
            macros: crate::macros::Macros::default(),
            palette: Default::default(),
            ai: Default::default(),
            plan: None,
            plan_parked: None,
            plan_behind: None,
            settings_held: (false, false),
            split_last: None,
            task: None,
            task_parked: None,
            task_job: None,
            task_held: None,
            task_answer: None,
            task_fold: false,
            task_declined: false,
            task_probing: false,
            task_queue: Vec::new(),
            task_after_decline: Vec::new(),
            task_batch: Vec::new(),
            task_plan: None,
            task_record: None,
            task_rewrite_retry: None,
            task_detached_record: None,
            task_rewrite_closes: Vec::new(),
            task_seq: 0,
            task_rewritten: 0,
            task_sent: Default::default(),
            notes_plan: None,
            parts_review: None,
            #[cfg(not(test))]
            recycle: Box::new(crate::recycle::SystemBin),
            #[cfg(test)]
            recycle: Box::new(crate::recycle::NoBin),
            picture: None,
            picture_serial: 0,
            picture_eats_left_release: false,
            mover: None,
            move_job: None,
            move_worker: Default::default(),
            #[cfg(test)]
            move_wait_in_test: true,
            #[cfg(target_os = "macos")]
            clipboard_image: None,
            #[cfg(target_os = "macos")]
            clipboard_worker: disk_scan::Worker::default(),
            move_busy: false,
            move_progress: None,
            move_revision: None,
            delete_job: None,
            delete_worker: Default::default(),
            delete_busy: false,
            split_job: None,
            split_worker: disk_scan::Worker::default(),
            split_write_origin: None,
            split_preview_origin: None,
            history_worker: disk_scan::HistoryWorker::default(),
            replace_origin: None,
            history_exit_waiting: false,
            history_exit_due: None,
            history_exit_bypass: false,
            prompt_read_sequence: 0,
            prompt_cache_revision: 0,
            history_save_error: None,
            history_generation: 0,
            workflow_reads: Vec::new(),
            runs_generation: 0,
            workflow_tabs: Default::default(),
            workflow_files: Default::default(),
            pending_files_reveal: None,
            undo_check: None,
            undo_check_worker: disk_scan::Worker::default(),
            split_preview: None,
            split_preview_worker: disk_scan::Worker::default(),
            split_found: None,
            split_edit: None,
            split_relink: plan::Relink::KeepTicks,
            #[cfg(test)]
            split_background_in_test: false,
            disk_exit: None,
            disk_timed_exit: false,
            note: None,
            importer: None,
            import_job: None,
            import_origin: None,
            import_dir: None,
            library_read_revision: 0,
            library_job: None,
            library_times_job: None,
            library_opens: Default::default(),
            settled: false,
            load_traced: false,
            colours_traced: false,
            wheel_rest: (0.0, 0.0),
            saved_sig: 0,
            session_retry: None,
            ai_tick: None,
            positions_for: None,
            completion: Default::default(),
        }
    }

    fn dark(&self) -> bool {
        self.docs.theme.is_dark(self.system_dark)
    }

    fn redraw(&mut self) {
        if self.motion.theme_fade.is_some() && self.overlay_closed_since_paint() {
            self.drop_theme_fade();
        }
        self.wants_frame = true;
    }

    fn overlay_mask(&self) -> (u16, [Option<u64>; 8]) {
        let present = [
            self.ui.popup.is_some(),
            self.ui.popup.as_ref().is_some_and(|p| p.sub().is_some()),
            self.ui.dialog.is_some(),
            self.ui.settings.is_some(),
            self.palette_open(),
            self.ui.tip.shown().is_some(),
            self.ai_panel_open(),
            self.plan_is_open(),
            self.task_is_open(),
            self.notes_plan.as_ref().is_some_and(|p| p.shown),
            self.mover.is_some(),
            self.importer.is_some(),
            self.note.is_some(),
            self.ui
                .settings
                .as_ref()
                .is_some_and(|f| f.menu_bounds().is_some()),
            self.parts_review_open(),
            self.picture_open(),
        ]
        .into_iter()
        .enumerate()
        .fold(0, |mask, (i, shown)| mask | (u16::from(shown) << i));
        let instances = [
            self.ui.popup.as_ref().map(|p| p.serial),
            self.ui.popup.as_ref().and_then(|p| p.sub_serial()),
            self.ui.dialog.as_ref().map(|d| d.serial),
            self.ui
                .settings
                .as_ref()
                .map(|_| self.motion.settings_serial),
            self.palette.open.as_ref().map(|p| p.serial),
            // A visible neighbour can replace a tip without a hidden frame in between.
            self.ui.tip.shown().map(|o| sig((o.key, &o.text))),
            self.ui.settings.as_ref().map(|f| f.page() as u64),
            self.picture.as_ref().map(|v| v.serial),
        ];
        (present, instances)
    }

    fn overlay_closed_since_paint(&self) -> bool {
        let (present, instances) = self.overlay_mask();
        let (painted, old) = self.painted_overlays;
        painted & !present != 0
            || old
                .into_iter()
                .zip(instances)
                .any(|(old, now)| old.is_some() && old != now)
    }

    /// A shown tip can have painted pixels, even if the input that dismisses it does not
    /// change anything else. A waiting tip has nothing to erase.
    fn hide_tip(&mut self) {
        let shown = self.ui.tip.shown().is_some();
        self.ui.hide_tip();
        if shown {
            self.redraw();
        }
    }

    /// Starts reading and watching the system's wish for less motion, once, unless nothing can
    /// move (a shot, a test, the Animations setting off).
    fn watch_motion(&mut self) {
        if self.motion.watching() {
            return;
        }
        self.motion.set_setting(self.docs.prefs.animations);
        let wake = self.docs.waker();
        self.motion.watch(move || wake(Wake::Motion));
    }

    fn logical(&self) -> (f32, f32) {
        (
            self.size.0 as f32 / self.scale,
            self.size.1 as f32 / self.scale,
        )
    }

    fn sync_theme(&mut self, painting: bool) {
        let closed = (self.motion.theme_fade.is_some() || self.dark() != self.pal.dark)
            && self.overlay_closed_since_paint();
        if !painting || closed {
            self.drop_theme_fade();
        }
        let dark = self.dark();
        let pal = if dark { theme::DARK } else { theme::LIGHT };
        if pal != self.pal {
            self.drop_theme_fade();
            if painting && !closed && self.can_capture_theme_frame() {
                let (w, h) = self.logical();
                let p = Painter::new(&mut self.screen, &mut self.gfx, self.scale);
                self.motion.theme_fade = Some(p.snapshot(Rect::new(0.0, 0.0, w, h)));
                self.motion.theme_serial = self.motion.theme_serial.wrapping_add(1);
            }
            self.pal = pal;
            self.full = true;
            self.view.clear();
            #[cfg(windows)]
            if let Some(w) = &self.window {
                style(w, dark, self.session.corners);
            }
        }
        if self.service_dark != Some(dark) {
            if let Some(s) = &self.service
                && self.service_dark.is_some()
            {
                s.set_dark(dark);
            }
            self.service_dark = Some(dark);
        }
    }

    fn can_capture_theme_frame(&mut self) -> bool {
        let (w, h) = self.size;
        if self.frames == 0
            || (w, h) != (self.screen.width, self.screen.height)
            || w == 0
            || h == 0
            || u64::from(w) * u64::from(h) > 2560 * 1600
            || !self.theme_is_flat()
            || self
                .window
                .as_ref()
                .is_some_and(|w| w.is_minimized() == Some(true))
        {
            return false;
        }
        // The settings may have just enabled motion after a launch with it off.
        self.watch_motion();
        self.motion.anim.animates()
    }

    fn theme_is_flat(&self) -> bool {
        self.frost.key().is_none()
            && self.docs.prefs.backdrop == mdshared_app::backdrop::Backdrop::Off
    }

    /// If the screen was partly blended, the next drawing must replace all of it.
    fn drop_theme_fade(&mut self) {
        if self.motion.theme_fade.take().is_some() {
            self.full = true;
        }
    }

    fn resize_theme_fade(&mut self, minimized: bool) {
        if minimized
            || self
                .motion
                .theme_fade
                .as_ref()
                .is_some_and(|s| s.bitmap_size() != self.size)
        {
            self.drop_theme_fade();
        }
    }

    fn blend_theme_frame(&mut self) -> bool {
        if let Some(under) = self.motion.theme_fade.take() {
            let t = self.motion.theme_presence();
            if t < 1.0 {
                under.crossfade(&mut self.screen, t);
                self.motion.theme_fade = Some(under);
            }
            true
        } else {
            false
        }
    }

    /// The "Window backdrop" setting: asks the system when the setting or the focus changed and
    /// repaints everything when the chrome turns frosted or flat. One comparison when it is off.
    fn sync_frost(&mut self) {
        let want = self.docs.prefs.backdrop;
        if !self.frost.concerns(want) {
            return;
        }
        // Without a window (`--shot`) there is nothing to show a backdrop behind.
        let Some(window) = self.window.clone() else {
            return;
        };
        #[cfg(windows)]
        let mut sys = mdshared_ui::frost::WindowSystem(hwnd(&window));
        // KDE Plasma (Wayland): the blur protocol on the window's own connection; elsewhere it
        // says no and the chrome stays flat.
        #[cfg(not(windows))]
        let mut sys = mdshared_ui::frost::BlurSystem(&window);
        if self.frost.sync(want, self.focused, &self.pal, &mut sys) {
            // The buffers carry alpha while the chrome is frosted (or the shadow's margin needs
            // it); a no-op where the surface cannot.
            #[cfg(not(windows))]
            self.sync_surface_alpha();
            // Every mark goes: the regions put theirs back when they are drawn frosted.
            for px in self.screen.pixels.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            self.full = true;
            self.expose = true;
            let state = if self.frost.key().is_some() {
                "frosted"
            } else {
                "flat"
            };
            self.trace
                .line(&format!("backdrop {}: chrome {state}", want.key()));
        }
    }

    /// Wayland buffers must carry alpha for a frosted chrome or the client-drawn margin.
    #[cfg(not(windows))]
    fn sync_surface_alpha(&mut self) {
        let alpha =
            self.frost.wants_alpha() || self.shadow.as_ref().is_some_and(|s| s.wants_alpha());
        if let Some(s) = self.surface.as_mut() {
            s.set_premultiplied_alpha(alpha);
        }
    }

    /// The caret shows: the text has the keyboard and the window has focus.
    fn text_focused(&self) -> bool {
        // Visual editing: the text has the keyboard only in an open block.
        !(self.visual.is_some() && self.visual_block().is_none())
            && !self.ui.find_focused
            && !self.preview_focused()
            && !self.ui.results.focused
            && !self.ui.library.focused
            && self.ui.pane_focus.focused().is_none()
            && self.ui.dialog.is_none()
            && !self.palette_open()
            && !self.ai_panel_open()
            && !self.plan_is_open()
            && !self.parts_review_open()
            && self.docs.active_ready().is_some()
    }

    // ---- documents -------------------------------------------------------------------------

    /// Takes in whatever the worker threads have sent. True if anything changed.
    fn drain(&mut self) -> bool {
        let dark = self.dark();
        let applied = self.docs.drain_loads(self.service.as_ref(), dark);
        if applied.active_ready {
            self.trace_load();
        }
        let mut changed = applied.active_ready;
        changed |= self.docs.drain_finds();
        if let Some(s) = &self.service {
            let colored = s.take();
            if !colored.is_empty() {
                changed |= self.docs.colored(colored);
                self.trace_colours();
            }
        }
        changed |= self.apply_positions_due();
        changed
    }

    /// In a windowed run, applies the position flags once their document is ready and the
    /// window has a size. True when they were applied.
    fn apply_positions_due(&mut self) -> bool {
        let Some(id) = self.positions_for else {
            return false;
        };
        let ready = self
            .docs
            .active_doc()
            .is_some_and(|d| d.id == id && d.ready().is_some());
        if !ready || self.window.is_none() {
            return false;
        }
        self.positions_for = None;
        self.apply_positions();
        true
    }

    fn trace_load(&mut self) {
        if self.load_traced || !self.trace.on {
            return;
        }
        let Some(doc) = self.docs.active_doc() else {
            return;
        };
        let Some(r) = doc.ready() else { return };
        self.load_traced = true;
        self.trace.stage(&format!(
            "load done: {} bytes, {} lines, {:.1} ms, {}, {}",
            r.info.file_bytes,
            r.buffer.len_lines(),
            r.info.elapsed.as_secs_f64() * 1000.0,
            r.info.encoding.label(),
            r.info.eol.style().label()
        ));
    }

    fn trace_colours(&mut self) {
        if self.colours_traced
            || !self.trace.on
            || !self
                .docs
                .active_ready()
                .is_some_and(|r| r.view.colors.generation > 0)
        {
            return;
        }
        self.colours_traced = true;
        self.trace.stage("first colours");
    }

    /// Asks the highlight worker for the visible lines and a screen each side, when the view has
    /// left the middle of what was asked last, the theme changed, or another document was asked.
    fn request_colours(&mut self) {
        let dark = self.pal.dark;
        let Some(service) = &self.service else {
            return;
        };
        let asked = self.service_doc;
        let Some(doc) = self.docs.active_doc_mut() else {
            return;
        };
        let (id, revision) = (doc.id, doc.revision);
        let Some(r) = doc.ready_mut() else { return };
        if !r.colourable {
            return;
        }
        let lines = r.buffer.len_lines();
        let vis = view::shown_lines(r);
        let screen = (r.view.view_lines.ceil() as usize).max(1);
        let ok = match &r.view.colors.requested {
            Some((req, d)) if *d == dark && asked == Some(id) => {
                let lo = if req.start == 0 { 0 } else { screen / 2 };
                let hi = if req.end >= lines { 0 } else { screen / 2 };
                vis.start >= req.start + lo && vis.end + hi <= req.end
            }
            _ => false,
        };
        if ok {
            return;
        }
        let want = vis.start.saturating_sub(screen)..(vis.end + screen).min(lines);
        service.view_slot(id, r.view.slot, revision, want.clone());
        r.view.colors.requested = Some((want, dark));
        self.service_doc = Some(id);
    }

    /// The colours of the second pane's lines: asked for beside the active document's.
    fn request_colours_other(&mut self) {
        let dark = self.pal.dark;
        let Some(service) = &self.service else {
            return;
        };
        self.docs.with_pane(1, |doc| {
            let (id, revision) = (doc.id, doc.revision);
            let Some(r) = doc.ready_mut().filter(|r| r.colourable) else {
                return;
            };
            let lines = r.buffer.len_lines();
            let vis = view::shown_lines(r);
            let screen = (r.view.view_lines.ceil() as usize).max(1);
            let ok = matches!(&r.view.colors.requested, Some((req, d))
                if *d == dark && vis.start >= req.start && vis.end <= req.end);
            if ok {
                return;
            }
            let want = vis.start.saturating_sub(screen)..(vis.end + screen).min(lines);
            service.peek_slot(id, r.view.slot, revision, want.clone());
            r.view.colors.requested = Some((want, dark));
        });
    }

    fn minimap_rect(&self, pane: usize) -> Option<Rect> {
        if pane == 0 {
            self.areas.minimap
        } else {
            self.areas.minimap_other
        }
    }

    /// Where a pane's minimap window and band are, from the view's layout of this frame.
    fn minimap_plan(&mut self, pane: usize, geom: Option<view::Geom>) -> Option<minimap::Plan> {
        let rect = self.minimap_rect(pane)?;
        let g = geom?;
        let scale = self.scale;
        self.docs.with_pane(pane, |doc| {
            Some(make_plan(doc.ready_mut()?, &g, rect, scale))
        })?
    }

    /// The colours of a pane's minimap window: asked for apart from the view's, with half a
    /// window more each side, when the window has left what was asked last, the theme changed or
    /// an edit made the answer stale.
    fn request_colours_map(&mut self, pane: usize) {
        self.map_lines[pane] = None;
        let dark = self.pal.dark;
        let Some(plan) = self.map_plan[pane] else {
            return;
        };
        let Some(service) = &self.service else {
            return;
        };
        let asked = self.docs.with_pane(pane, |doc| {
            let (id, revision) = (doc.id, doc.revision);
            let r = doc.ready_mut().filter(|r| r.colourable)?;
            let (first, n) = (plan.first_row(), plan.row_count());
            let win = minimap::lines_of_rows(first..first + n, |row| r.line_at_row(row));
            let ok = matches!(&r.view.map_colors.requested, Some((req, d))
                if *d == dark && win.start >= req.start && win.end <= req.end);
            let want =
                (!ok).then(|| minimap::lines_of_rows(plan.colour_rows(), |row| r.line_at_row(row)));
            if let Some(want) = &want {
                r.view.map_colors.requested = Some((want.clone(), dark));
                service.map_slot(id, r.view.slot, revision, want.clone());
            }
            Some(win)
        });
        self.map_lines[pane] = asked.flatten();
    }

    /// The hidden first frame waits until `deadline` for the colours of the lines it shows, but
    /// not for those of lines over the language's limit, which the worker's first answer leaves
    /// plain and its next one colours (D-316).
    fn wait_first_colours(&mut self, deadline: Instant) {
        loop {
            self.compose_layout_only();
            let want =
                self.docs.active_ready().is_some_and(|r| r.colourable) && !self.settled_with(false);
            if !want || Instant::now() >= deadline {
                break;
            }
            let Some(s) = &self.service else { break };
            let colored = s.wait(deadline);
            if !colored.is_empty() {
                self.docs.colored(colored);
                self.trace_colours();
            }
        }
    }

    /// Loading, colouring and searching have nothing left for the active document.
    fn is_settled(&self) -> bool {
        self.settled_with(true)
    }

    /// [`is_settled`](Self::is_settled), or with `full` false what the first frame waits for: it
    /// does not wait for the minimap's colours (the minimap draws in the text colour until they
    /// come), nor for those of lines over the language's limit (the worker's first answer leaves
    /// them plain, D-316); a `--shot` and the idle trace wait for both.
    fn settled_with(&self, full: bool) -> bool {
        let Some(doc) = self.docs.active_doc() else {
            return true;
        };
        match &doc.state {
            DocState::Pending | DocState::Loading => false,
            DocState::Failed(_) => true,
            DocState::Ready(r) => {
                if doc.is_loading() || r.find.searching {
                    return false;
                }
                if !r.colourable {
                    return true;
                }
                // The second pane's colours too.
                let other = self.docs.pane_view(1);
                // The minimaps' windows too, once they have been laid out.
                let dark = self.dark();
                let mapped = |pane: usize, v: &crate::docs::ViewState| {
                    !full
                        || (!v.colors.partial
                            && self.map_lines[pane]
                                .as_ref()
                                .is_none_or(|w| v.map_colors.covers(w, dark)))
                };
                mapped(0, &r.view)
                    && r.view.colors.covers(&view::shown_lines(r), self.dark())
                    && other.is_none_or(|(_, o, v)| {
                        !o.colourable
                            || (v
                                .colors
                                .covers(&view::shown_lines_in(&o.buffer, v), self.dark())
                                && mapped(1, v))
                    })
            }
        }
    }

    // ---- frame -----------------------------------------------------------------------------

    /// The signature of a pane's minimap: what it draws from the document and the pane's view.
    fn minimap_sig(
        &self,
        common: impl Hash,
        pane: usize,
        doc: &crate::docs::Doc,
        shown: Option<(&crate::docs::Ready, &crate::docs::ViewState)>,
    ) -> u64 {
        let state = shown.map(|(r, v)| {
            sig((
                v.map_colors.generation,
                v.colors.generation,
                v.folds.ranges(),
                r.buffer.len_lines(),
                // What the column marks over the rows.
                (v.sel.range(), v.sel.caret, pane == 0),
                (!v.extra.is_empty()).then(|| sig(&v.extra)),
                (r.find.generation, v.find_current, v.scope()),
                &r.bookmarks,
                v.align.as_ref().map(|a| a.stamp),
            ))
        });
        let plan = self.map_plan[pane].map(|p| {
            (
                p.top_px,
                p.rows,
                p.col_h,
                p.band_first.to_bits(),
                p.band_rows.to_bits(),
            )
        });
        let slot = shown.map_or(0, |(_, v)| v.slot);
        let drag = matches!(self.ui.drag, Some(Drag::Minimap { doc: d, slot: s, .. }) if d == doc.id && s == slot);
        sig((common, doc.id, doc.revision, plan, state, self.dark(), drag))
    }

    fn region_sig(&self, r: Region, rect: Option<Rect>) -> u64 {
        let ui = &self.ui;
        let hov = |h: Option<Hit>| h.filter(|h| h.region() == Some(r) && *h != Hit::Text);
        let common = (
            bits(rect),
            hov(ui.hover),
            hov(ui.pressed),
            self.scale.to_bits(),
        );
        match r {
            Region::Title => {
                let missing: Vec<bool> = self.docs.tabs.iter().map(|d| d.missing).collect();
                let drag = match ui.drag {
                    Some(Drag::Tab { index, moving, .. }) => Some((index, moving)),
                    _ => None,
                };
                sig((
                    common,
                    self.maximized,
                    self.docs.labels(),
                    (self.docs.active(), self.docs.other()),
                    missing,
                    drag,
                ))
            }
            Region::Bar => {
                let has_matches = self
                    .docs
                    .active_ready()
                    .is_some_and(|r| !r.find.matches.is_empty());
                sig((
                    (common, chrome::preview_button(&self.docs), self.format),
                    self.docs.theme.to_setting(),
                    ui.find.text(),
                    ui.find.caret(),
                    ui.find_focused,
                    (
                        ui.find_focused && ui.caret_on,
                        (ui.replace_open, ui.field),
                        (ui.match_case, ui.whole_word, ui.regex),
                        ui.replace.text(),
                        (
                            ui.replace.caret(),
                            self.docs
                                .active_ready()
                                .map(|r| (r.view.replace_scope.clone(), r.view.scope_on)),
                        ),
                        (ui.goto.text(), ui.goto.caret(), ui.naming),
                        ui.field().preedit().map(|p| (&p.text, p.cursor)),
                    ),
                    chrome::find_label(&self.docs),
                    ui.panes.files,
                    (ui.popup_kind(), self.docs.active().is_some(), has_matches),
                    // New, Save and AI edit (issue #8): Save is lit by an edit, AI edit is there
                    // while the AI is on; the Preview button's tooltip follows its mode.
                    (
                        self.docs.active_doc().is_some_and(|d| d.modified()),
                        self.docs.active_ready().is_some(),
                        self.docs.prefs.ai_connection == mdedit_core::ai::Connection::Off,
                        chrome::button_mode(&self.docs),
                    ),
                    (
                        self.docs
                            .updates
                            .bar()
                            .map(|s| crate::updater::Updates::bar_label(&crate::updater::APP, s)),
                        self.docs.updates.relaunch_target().is_some(),
                        self.docs.crash.is_some(),
                        (self.docs.stale.len(), self.docs.rename_bar()),
                        self.motion
                            .banner_t
                            .map(|t| crate::motion::banner_height(t) as u16),
                    ),
                ))
            }
            Region::Files if ui.outline.on => {
                let drag = matches!(
                    ui.drag,
                    Some(Drag::Splitter { .. })
                        | Some(Drag::Thumb {
                            target: Scroller::Files,
                            ..
                        })
                );
                sig((
                    common,
                    ui.outline.generation,
                    (ui.pane_cursor, ui.pane_focus.ring_visible(ui.pane_face())),
                    ui.outline.scroll.to_bits(),
                    crate::outline::caret_row(&self.docs, &ui.outline),
                    self.docs.active_doc().map(|d| d.id),
                    drag,
                ))
            }
            Region::Files if ui.library.on => {
                let active = self.docs.active_doc().and_then(|d| d.path.clone());
                let drag = matches!(
                    ui.drag,
                    Some(Drag::Splitter { .. })
                        | Some(Drag::Thumb {
                            target: Scroller::Files,
                            ..
                        })
                );
                // A note being dragged: its row, the heading it would go into, and where the
                // pointer is, because the chip is drawn at it and no row changes as it moves.
                let note_drag = match ui.drag {
                    Some(Drag::LibraryNote { row, x, y, moving }) => Some((
                        row,
                        moving,
                        (ui.library.drop, ui.library.gap),
                        x.to_bits(),
                        y.to_bits(),
                        ui.mouse.0.to_bits(),
                        ui.mouse.1.to_bits(),
                    )),
                    _ => None,
                };
                // A note row is its file too: two notes of one title that swap places show
                // their folders, and are drawn again (review of #53, F24). The file's bytes, not
                // its `Path`: a `Path` hashes component by component, a cost on every frame.
                let rows: Vec<_> = ui
                    .library
                    .rows
                    .iter()
                    .map(|r| {
                        let note = match &r.kind {
                            crate::library_pane::Kind::Note { path, missing, .. } => {
                                Some((path.as_os_str(), *missing))
                            }
                            _ => None,
                        };
                        (r.depth, r.label.as_str(), r.home.as_deref(), note)
                    })
                    .collect();
                // The name box and the cursor are drawn in the pane: what is typed, where its
                // caret and selection are, whether it blinks, and the keyboard's row.
                let boxed = ui.find_focused && ui.field == crate::ui::BarField::Library;
                let name = ui.library.edit.as_ref().map(|e| {
                    (
                        e.at,
                        e.depth,
                        ui.library.field.text(),
                        ui.library.field.caret(),
                        ui.library.field.preedit().map(|p| (&p.text, p.cursor)),
                        (boxed, boxed && ui.caret_on),
                    )
                });
                sig((
                    (common, rows, active),
                    ui.library.scroll.to_bits(),
                    ui.library.rows.len(),
                    drag,
                    note_drag,
                    name,
                    (ui.library.cur, ui.library.focused),
                    // The "Plan ready" row at the foot: its count, and whether a plan is kept.
                    self.plan_parked.as_ref().map(|p| p.plan.notes().len()),
                    // The row that says how many groups exceeded the reader's limit.
                    self.docs.library.omitted,
                    // The ages beside the notes in sight (D-307): they move with the clock and
                    // with a save, not with the rows.
                    ui.library
                        .shown_ages(&self.docs.library_times, std::time::SystemTime::now()),
                ))
            }
            Region::Files => {
                let active = self.docs.active_doc().and_then(|d| d.path.clone());
                let drag = matches!(
                    ui.drag,
                    Some(Drag::Splitter { .. })
                        | Some(Drag::Thumb {
                            target: Scroller::Files,
                            ..
                        })
                );
                let rows: Vec<(u16, bool)> = ui
                    .tree
                    .rows()
                    .iter()
                    .map(|r| (r.depth, r.expanded))
                    .collect();
                sig((
                    common,
                    ui.tree.root(),
                    rows,
                    active,
                    ui.panes.files_scroll.to_bits(),
                    (ui.pane_cursor, ui.pane_focus.ring_visible(ui.pane_face())),
                    drag,
                ))
            }
            Region::Text | Region::Other => {
                let second = r == Region::Other;
                let shown = if !second {
                    self.docs.active()
                } else {
                    self.docs.pane1()
                };
                let Some(doc) = shown.map(|i| &self.docs.tabs[i]) else {
                    return sig((common, "empty", self.docs.recents.paths()));
                };
                let thumbs = match ui.drag {
                    Some(Drag::Thumb { target, .. }) => Some(target),
                    _ => None,
                };
                let state = match &doc.state {
                    DocState::Pending => sig(0u8),
                    DocState::Loading => {
                        let (done, total) = doc.progress();
                        sig((1u8, done * 100 / total.max(1)))
                    }
                    DocState::Failed(e) => sig((2u8, e)),
                    DocState::Ready(r) => {
                        // The view this pane shows: the document's second one in the second
                        // pane of a document shown twice.
                        let v = match (second && self.docs.same_file, r.twin.as_deref()) {
                            (true, Some(t)) => t,
                            _ => &r.view,
                        };
                        let sel = v.sel.range();
                        let preedit = (!second)
                            .then(|| self.view.preedit.as_ref().map(|p| (&p.text, p.cursor)))
                            .flatten();
                        sig((
                            (3u8, preedit),
                            (v.top.to_bits(), v.top_row, r.wrap),
                            v.left.to_bits(),
                            (!sel.is_empty()).then_some((sel.start, sel.end)),
                            (!v.extra.is_empty()).then(|| sig(&v.extra)),
                            (!r.bookmarks.is_empty()).then(|| sig(&r.bookmarks)),
                            (!v.folds.is_empty()).then(|| sig(v.folds.ranges())),
                            r.find.generation,
                            v.colors.generation,
                            (v.widest.to_bits(), r.buffer.len_lines()),
                            (v.brackets(&r.buffer, r.revision), v.scope()),
                            v.align.as_ref().map(|a| (a.stamp, a.fresh)),
                        ))
                    }
                };
                sig((
                    common,
                    doc.id,
                    doc.revision,
                    doc.missing,
                    doc.changed_on_disk,
                    state,
                    self.dark(),
                    thumbs,
                    self.view.zoom,
                    self.docs.whitespace,
                ))
            }
            Region::Minimap | Region::MinimapOther => {
                let pane = usize::from(r == Region::MinimapOther);
                let Some((doc, ready, v)) = self.docs.pane_view(pane) else {
                    let Some(doc) = if pane == 0 {
                        self.docs.active()
                    } else {
                        self.docs.pane1()
                    }
                    .map(|i| &self.docs.tabs[i]) else {
                        return sig((common, "empty"));
                    };
                    return self.minimap_sig(common, pane, doc, None);
                };
                self.minimap_sig(common, pane, doc, Some((ready, v)))
            }
            Region::Preview => match &self.preview {
                Some(p) => {
                    let drag = matches!(
                        ui.drag,
                        Some(Drag::Thumb {
                            target: Scroller::Page,
                            ..
                        })
                    );
                    sig((
                        common,
                        p.generation,
                        p.ended.as_deref(),
                        self.docs.active_doc().map(|doc| (doc.id, previewable(doc))),
                        self.dark(),
                        drag,
                    ))
                }
                None => sig((common, "closed")),
            },
            Region::Status => sig((
                common,
                status::fields(&self.docs),
                self.dark(),
                self.docs.ai_status.as_ref().map(|_| self.docs.ai_phase),
            )),
            Region::Results => {
                let drag = matches!(
                    ui.drag,
                    Some(Drag::Thumb {
                        target: Scroller::Results,
                        ..
                    })
                );
                sig((
                    common,
                    ui.results.generation,
                    ui.results.scroll.to_bits(),
                    drag,
                    self.dark(),
                    ui.results.replace.sig(),
                    (ui.find_focused && ui.field == BarField::ResultsReplace)
                        .then_some(ui.caret_on),
                    ui.results.replace.field.caret(),
                    (
                        ui.find_focused
                            && matches!(ui.field, BarField::ResultsFolder | BarField::ResultsKinds),
                        ui.field,
                        ui.caret_on,
                    ),
                    (
                        ui.results.folder.text(),
                        ui.results.folder.caret(),
                        ui.results.kinds.text(),
                        ui.results.kinds.caret(),
                    ),
                ))
            }
        }
    }

    /// What the caret looks like: where it is and whether it shows.
    fn caret_state(&self) -> (u64, Option<usize>) {
        let Some(r) = self.docs.active_ready() else {
            return (0, None);
        };
        let visible = self.text_focused() && self.focused && self.ui.caret_on;
        let line = r.buffer.line_of(r.view.sel.caret);
        (
            sig((r.view.sel.caret, visible, r.view.extra.len())),
            Some(line),
        )
    }

    /// Composes one frame into `screen` and returns the device-px rectangles changed.
    fn compose(&mut self) -> (Vec<(i32, i32, i32, i32)>, FrameTimes) {
        self.motion.set_setting(self.docs.prefs.animations);
        let clean = if self.dark() != self.pal.dark
            && self.overlay_closed_since_paint()
            && self.can_capture_theme_frame()
        {
            // Draw the live overlays in the old palette before taking the one theme snapshot.
            // This pass is never presented; only the blend from it is.
            self.drop_theme_fade();
            self.full = true;
            Some(self.compose_frame(Some(self.drawn_theme_choice)).1)
        } else {
            None
        };
        let (damage, mut times) = self.compose_frame(None);
        if let Some(clean) = clean {
            times.layout += clean.layout;
            times.paint += clean.paint;
            times.compose += clean.compose;
        }
        if self.window.is_none() {
            // Tests and headless shots use the composed bitmap as their display.
            self.frame_presented();
        }
        (damage, times)
    }

    fn compose_frame(
        &mut self,
        cleanup_theme: Option<ThemeChoice>,
    ) -> (Vec<(i32, i32, i32, i32)>, FrameTimes) {
        self.ai_review_sync();
        // A menu holds the caret still, shown: no blink frame draws the lines under it again,
        // which a frosted menu would blur again (8 ms at scale 1.5, D-320). The caret blinks
        // again when the menu closes (`timers`).
        if self.ui.popup.is_some() {
            self.ui.caret_on = true;
            self.ui.caret_due = None;
        }
        let mut times = FrameTimes::default();
        let t0 = Instant::now();
        let frame_at = self.motion.now();
        self.motion.anim.begin_frame(frame_at);
        // Capture the previous drawing, never the replacement bitmap for a new size.
        if cleanup_theme.is_none() {
            self.sync_theme(true);
        }
        let paint_theme = cleanup_theme.unwrap_or(self.docs.theme);
        let (pw, ph) = (self.size.0.max(1), self.size.1.max(1));
        if self.screen.width != pw || self.screen.height != ph {
            self.screen = Bitmap::new(pw, ph);
            // `Bitmap::new` is all zero, alpha included; a pixel no region paints would stay
            // transparent. The window's blit ignores alpha, the client-drawn shadow's surface
            // does not (the compare view with minimaps once left one column unpainted, as black;
            // the layouts tile now, see `a_split_view_leaves_no_pixel_unpainted`).
            // The colour stays black, as it always was.
            for px in self.screen.pixels.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            self.full = true;
        }
        self.sync_frost();
        // Frost or motion policy may have changed without another palette flip.
        if self.motion.theme_fade.is_some() {
            if !self.motion.anim.animates() || !self.theme_is_flat() {
                self.drop_theme_fade();
            }
            self.resize_theme_fade(false);
            self.full = true;
        }
        self.compare_sync();
        self.docs.sync_wrap();
        let (w, h) = self.logical();
        self.drop_undone_switches();
        self.format = crate::format_bar::shown(&self.docs);
        self.motion
            .sync_banners(self.banner_flags(), self.docs.rename_offer);
        self.sync_side_by_side();
        self.relayout_areas_for(self.motion.banner_t);
        // Lay the text out first: it clamps the scroll and says which lines want colours.
        let text = self.areas.text;
        let mut geom = None;
        if let Some(doc) = self.docs.active_doc_mut() {
            geom = self.view.layout(doc, text, self.scale);
        }
        let mut geom_other = None;
        if let Some(rect) = self.areas.other {
            let inner = crate::ui::split_inner(
                rect,
                self.docs.other_left,
                1.0 / self.scale,
                self.areas.minimap_other.is_some(),
            );
            let (view, scale) = (&mut self.view, self.scale);
            geom_other = self
                .docs
                .with_pane(1, |doc| view.layout(doc, inner, scale))
                .flatten();
        }
        self.request_colours();
        self.request_colours_other();
        self.map_plan = [self.minimap_plan(0, geom), self.minimap_plan(1, geom_other)];
        self.request_colours_map(0);
        self.request_colours_map(1);
        self.follow_active_file();
        let waker = self.docs.waker();
        self.ui
            .outline
            .sync(&self.docs, self.areas.files.is_some(), &waker);
        times.layout = t0.elapsed();

        let t1 = Instant::now();
        let mut dirty = [self.full; 10];
        for r in REGIONS {
            let rect = self.areas.region(r);
            let s = self.region_sig(r, rect);
            if s != self.sigs[r.index()] {
                self.sigs[r.index()] = s;
                dirty[r.index()] = true;
            }
        }
        // A group with something in flight draws its part again at each of its deadlines (D1):
        // the tree's turning chevrons damage the pane, and the Settings form, which covers the
        // window, damages all of it.
        let now = self.motion.now();
        if self.motion.sidebar_due.due(now) {
            dirty[Region::Files.index()] = true;
        }
        if self.motion.title_due.due(now) {
            dirty[Region::Title.index()] = true;
        }
        if self.ui.settings.is_some() && self.motion.settings_due.due(now) {
            self.full = true;
            dirty = [true; 10];
        }
        for r in REGIONS {
            if self.areas.region(r).is_none() {
                dirty[r.index()] = false;
                self.hits[r.index()].clear();
            }
        }
        // The caret alone: repaint the lines it left and entered.
        let (caret_sig, caret_line) = self.caret_state();
        let ti = Region::Text.index();
        let mut bands: Option<Vec<usize>> = None;
        if caret_sig != self.caret_sig && !dirty[ti] {
            let mut lines: Vec<usize> = self.caret_line.into_iter().chain(caret_line).collect();
            lines.dedup();
            // With word wrap a line's place depends on the rows above it: the whole text is
            // painted.
            // Several carets are on several lines, and folds move the lines below them: the
            // same.
            let wrapped = self.docs.active_ready().is_some_and(|r| {
                r.wrapped() || !r.view.extra.is_empty() || !r.view.folds.is_empty()
            });
            if lines.is_empty() || wrapped {
                dirty[ti] = true;
            } else {
                bands = Some(lines);
            }
        }
        self.caret_sig = caret_sig;

        // Overlays: lay them out, then redraw every region under them if they or those changed.
        let pal = self.pal;
        // The toasts follow the status message, on the frame's clock; asked on every frame.
        self.motion.sync_toasts(self.docs.toast_line(), frame_at);
        // Each bubble with its presence: 1 at rest.
        let mut bubbles: Vec<(Bubble, f32)> = Vec::new();
        // The toasts, as the toolkit places them, each with its presence.
        let mut toasts: Vec<(RichToast, f32, String, bool, f32)> = Vec::new();
        let mut task_tip = None;
        // A tooltip with a shortcut: the label, then the key drawn apart from it.
        let mut key_tip: Option<(ShortcutTip, f32)> = None;
        {
            let mut p = Painter::new(&mut self.screen, &mut self.gfx, self.scale);
            let page = self.areas.text;
            // The toasts, the newest last: it stands at the bottom, and drawing it after the
            // ones above it puts its body over the shadow they throw. Each lifted above the
            // ones under it to a whole device pixel (so its text stays on the grid), at its
            // presence. One that would reach above the page (a short window) is left out,
            // except the bottom one: a window however short still shows its one status.
            for s in self.motion.toast_frame.iter().rev() {
                // Placed at rest, then drawn `up` higher: the lift is a whole number of device
                // pixels (`toast_y`), so its text stays on the grid it has at rest.
                let b = s.toast.place(
                    &mut p,
                    page.cx(),
                    page.bottom() - TOAST_BOTTOM,
                    page.w - 32.0,
                );
                let up = b.rect.y - crate::motion::toast_y(b.rect.y, s.lift, self.scale);
                if s.lift > 0.0 && b.rect.y - up < page.y + crate::motion::TOAST_GAP {
                    continue;
                }
                let glyphed = s.toast != Toast::new(s.text.as_str());
                toasts.push((b, s.t, s.text.clone(), glyphed, up));
            }
            // The tooltip fades in where the eye already is (`document::TIP`), and is gone at
            // once: with motion off the presence is 1 on its first frame, the pixels of before.
            let tip = self.ui.tip.shown();
            let tip_t = self.motion.tip_presence(tip.is_some());
            if let Some(o) = tip {
                if matches!(o.key, Hit::TaskSegment(_)) {
                    task_tip = Some((
                        Bubble::tip_wrapped(&mut p, &o.text, o.anchor, w, h, 340.0),
                        tip_t,
                        sig((o.key, &o.text)),
                    ));
                } else if let Some((label, key)) = o.text.split_once(chrome::TIP_KEY) {
                    key_tip = Some((
                        Bubble::tip_shortcut(&mut p, label, key, o.anchor, w, h),
                        tip_t,
                    ));
                } else {
                    bubbles.push((Bubble::tip(&mut p, &o.text, o.anchor, w, h), tip_t));
                }
            }
            // A menu that hangs flush under its bar button and across it is joined to it: the
            // button is drawn as its tab.
            let tab = self.ui.popup.as_ref().and_then(|popup| {
                chrome::bar_tab(&self.docs, popup.kind, |hit| {
                    self.hits
                        .iter()
                        .flatten()
                        .find(|(h, _)| *h == hit)
                        .map(|(_, r)| *r)
                })
            });
            if let Some(popup) = self.ui.popup.as_mut() {
                let room = menu_room(self.areas.title, w, h);
                popup.place_in(&mut p, room);
                popup.tab = tab.filter(|t| mdshared_ui::menu::joins(t.rect, popup.root().rect()));
            }
        }
        self.toast_until = self.motion.toasts_due();
        // Read the system's wish once the window settles, or before an entrance that can
        // fade if the setting was off then.
        if !self.motion.watching()
            && (self.ui.settings.is_some()
                || self
                    .ui
                    .popup
                    .as_ref()
                    .is_some_and(|p| crate::motion::fades(p.kind)))
        {
            self.watch_motion();
        }
        let menus = self.motion.menus(self.ui.popup.as_ref());
        // A frosted menu took its copy where its entrance first drew it, a few px off its place;
        // the frame it arrives on takes it again where it rests, so a menu at rest is the same
        // pixels whether it faded in or not.
        if let (Some(now), Some(was), Some(popup)) =
            (menus, self.motion.drawn, self.ui.popup.as_mut())
        {
            if was.main.1 < 1.0 && now.main.1 >= 1.0 {
                popup.root_mut().under_changed();
            }
            if was.sub.is_some_and(|s| s.1 < 1.0)
                && now.sub.is_some_and(|s| s.1 >= 1.0)
                && let Some(sub) = popup.sub_mut()
            {
                sub.under_changed();
            }
        }
        let settings_t = self
            .ui
            .settings
            .as_ref()
            .map(|f| self.motion.settings_presence(f.menu_rect().is_some()));
        // The command palette's pop, asked each frame (at rest 1, so it draws as it does now).
        self.motion.palette_t = if self.palette.open.as_ref().is_some_and(|p| !p.anchored) {
            self.motion.palette()
        } else {
            1.0
        };
        // A toast touches more as it rises and sinks than at rest.
        let mut bounds: Vec<Rect> = toasts
            .iter()
            .map(|(b, .., up)| {
                let r = b.presence_bounds();
                Rect::new(r.x, r.y - up, r.w, r.h)
            })
            .collect();
        bounds.extend(bubbles.iter().map(|(b, _)| b.bounds()));
        if let Some((tip, _)) = &key_tip {
            bounds.push(tip.presence_bounds());
        }
        if let Some((tip, _, _)) = &task_tip {
            bounds.push(tip.presence_bounds());
        }
        if let Some(popup) = &self.ui.popup {
            bounds.push(popup.root().presence_bounds());
            if let Some(tab) = popup.tab_bounds() {
                bounds.push(tab);
            }
            if let Some(s) = popup.sub() {
                bounds.push(s.presence_bounds());
            }
        }
        let parts_shown = self.parts_review_open();
        if self.ui.dialog.is_some()
            || self.picture.is_some()
            || self.ui.settings.is_some()
            || self.ai_panel_open()
            || self.plan_is_open()
            || self.task_is_open()
            || parts_shown
        {
            bounds.push(Rect::new(0.0, 0.0, w, h));
        }
        let field = self
            .palette
            .open
            .as_ref()
            .filter(|p| p.anchored)
            .and_then(|_| self.hit_rect(Hit::StatusLanguage));
        if let Some(p) = self.palette.open.as_mut() {
            // What the card touches at any presence: its own bounds, from the pop it enters
            // by (never an invented inset).
            let (window, title) = crate::palette::placement(p, field, w, h);
            p.palette.layout(window, title);
            // The query box's edit menu can reach past the card: what it covered, as last
            // placed, is under the palette too. A menu placed for the first time is added by
            // the draw. Before the card's own bounds, which the draw keeps last.
            if let Some(menu) = p.palette.edit_menu_bounds() {
                bounds.push(menu);
            }
            bounds.push(p.palette.presence_bounds());
        }
        let cards_live = self.ui.settings.is_none();
        let osig = sig((
            (
                toasts
                    .iter()
                    .map(|(b, t, text, glyphed, up)| {
                        (
                            text.as_str(),
                            *glyphed,
                            b.rect.x.to_bits(),
                            (b.rect.y - up).to_bits(),
                            t.to_bits(),
                        )
                    })
                    .collect::<Vec<_>>(),
                bubbles
                    .iter()
                    .map(|(b, t)| {
                        (
                            b.kind,
                            b.text.as_str(),
                            b.rect.x.to_bits(),
                            b.rect.y.to_bits(),
                            // A toast coming or going is drawn anew on each frame of it.
                            t.to_bits(),
                        )
                    })
                    .collect::<Vec<_>>(),
                key_tip.as_ref().map(|(tip, t)| {
                    let r = tip.rect();
                    (
                        tip.label(),
                        tip.shortcut(),
                        r.x.to_bits(),
                        r.y.to_bits(),
                        t.to_bits(),
                    )
                }),
                task_tip.as_ref().map(|(tip, t, id)| {
                    let r = tip.rect();
                    (id, r.x.to_bits(), r.y.to_bits(), t.to_bits())
                }),
            ),
            self.ui.popup.as_ref().map(|p| {
                (
                    // Which menu, and where: another of the same kind and rows opened elsewhere
                    // (a right-click in the selection after Shift+F10) is drawn, and the old
                    // one's place drawn again (F3).
                    (p.kind, p.serial, p.cues),
                    (bits(Some(p.root().rect())), bits(p.sub().map(|s| s.rect()))),
                    (
                        p.root().hover,
                        p.root().pointer_hover_fill_only(),
                        p.root().scroll().to_bits(),
                    ),
                    p.root().items.len(),
                    (p.kind == PopupKind::Ai)
                        .then(|| crate::ai_ui::menu_modify_at(p.root(), self.ui.mouse)),
                    p.sub().map(|s| {
                        (
                            p.sub_kind(),
                            s.hover,
                            s.pointer_hover_fill_only(),
                            s.scroll().to_bits(),
                            // A saved prompt's Modify button lit under the pointer (the owner:
                            // it lit only half a second later, with the next other change).
                            (p.sub_kind() == Some(PopupKind::Ai))
                                .then(|| crate::ai_ui::menu_modify_at(s, self.ui.mouse)),
                        )
                    }),
                )
            }),
            (
                settings_t.map(|t| (self.ui.overlay_tick, self.ui.caret_on, t.to_bits())),
                self.picture.as_ref().map(|v| v.serial),
            ),
            self.ui.dialog.as_ref().map(|d| {
                (
                    d.kind,
                    d.scroll.to_bits(),
                    self.ui.dlg_hover_row,
                    self.docs.recents.paths().len(),
                    (
                        self.ui.runs.sel,
                        self.ui.runs.list.len(),
                        self.ui.runs.unread.len(),
                    ),
                    self.docs.updates.about_label(),
                    self.docs.check_updates,
                    self.ui
                        .results
                        .replace
                        .confirm
                        .as_ref()
                        .map(|c| (c.ticks.clone(), c.backup, c.show_skipped, c.cursor)),
                )
            }),
            self.ui
                .dialog
                .as_ref()
                .map(|_| (self.ui.hover, self.ui.pressed)),
            // The palette does not say what changed inside: every event it handled raised the
            // tick; the caret's blink is the one thing that changes alone.
            self.palette.open.is_some().then_some((
                self.palette.tick,
                self.ui.caret_on,
                self.motion.palette_t.to_bits(),
            )),
            // The AI panels raise their tick for every change, as the palette does.
            self.ai_panel_open().then_some((
                self.ai.tick,
                self.ai.hover,
                self.ai.pressed,
                self.ui.caret_on,
            )),
            // Behind Settings the cards and the task window draw nothing (D-311): their ticks
            // and carets would repaint Settings for nothing.
            // The plan screen raises its tick for every change of what it shows, and the
            // pointer's place is in its signature; the caret's blink matters only while a name
            // is being typed.
            self.plan
                .as_ref()
                .filter(|_| cards_live)
                .map(|s| (s.sig(), s.edit.is_some() && self.ui.caret_on)),
            // The move card raises its tick for every change, as the plan screen does.
            self.mover.as_ref().filter(|_| cards_live).map(|m| m.sig()),
            // The AI task window over files raises its tick for every change too.
            self.task.as_ref().filter(|_| cards_live).map(|s| {
                (
                    (s.tick, s.hover, s.pressed, self.ui.caret_on),
                    self.notes_plan
                        .as_ref()
                        .map(|c| (c.shown, c.sig(self.ui.caret_on))),
                )
            }),
            // The Markdown note card does too.
            self.note.as_ref().filter(|_| cards_live).map(|n| n.sig()),
            // So does the import card; the caret blinks in a scheme name being typed.
            self.importer
                .as_ref()
                .filter(|_| cards_live)
                .map(|c| c.sig(self.ui.caret_on)),
        ));
        // A menu's hovered row fading is a change inside the popup: its bounds are drawn again
        // at each of the group's deadlines, as a region is.
        let rows_due = menus.is_some() && self.motion.rows_due.due(now);
        let parts_frame = self.parts_review.as_ref().filter(|_| parts_shown).map(|c| {
            (
                c.tick,
                c.rename
                    .as_ref()
                    .map(|e| (self.ui.caret_on, e.input.edit_menu_bounds())),
                c.menu.is_some(),
            )
        });
        let parts_changed = parts_frame != self.parts_frame;
        // A question can close and reopen before the next paint with the same signature.
        // Its new buttons only take input after that question has actually been presented.
        let new_dialog = self.ui.dialog.as_ref().is_some_and(|d| !d.drawn);
        let other_overlay_changed = osig != self.overlay_sig || rows_due || new_dialog;
        // A review already on screen has an opaque interior. If nothing else changed, leave
        // the editor, dimming, title and shadow as painted. A rename's edit menu drawn last
        // time wholly inside that interior is wiped by repainting it, whether the menu now
        // stands, moves or has closed; one opening is drawn over what is there. One that
        // reached past it needs a whole frame: its shadow would fall on its own old pixels.
        let within = |m: Rect| {
            self.parts_review.as_ref().is_some_and(|c| {
                let b = crate::parts_draw::inside(w, h, c);
                m.x >= b.x && m.y >= b.y && m.right() <= b.right() && m.bottom() <= b.bottom()
            })
        };
        // A part's row menu reaches past the body and is drawn over the whole frame: while one
        // is open, and in the frame it closes, the card is drawn whole.
        let same_shape = match (self.parts_frame, parts_frame) {
            (Some((_, _, true)), _) | (_, Some((_, _, true))) => false,
            (Some((_, None, _)), Some((_, None, _))) => true,
            (Some((_, Some((_, was)), _)), Some((_, Some(_), _))) => was.is_none_or(within),
            _ => false,
        };
        let parts_only = parts_changed
            && self
                .parts_review
                .as_ref()
                .is_some_and(|c| c.report.is_none())
            && same_shape
            && !other_overlay_changed
            && !self.full
            && !dirty.iter().any(|&d| d)
            && bands.is_none()
            && self.frost.key().is_none()
            && self.motion.backing.is_none()
            && w >= 520.0
            && h >= 400.0
            && bubbles.is_empty()
            && toasts.is_empty()
            && key_tip.is_none()
            && self.ui.popup.is_none()
            && self.ui.dialog.is_none()
            && !self.ai_panel_open()
            && self.plan.is_none()
            && !self.palette_open()
            && self.mover.is_none()
            && self.importer.is_none()
            && self.note.is_none();
        let overlay_changed = other_overlay_changed || (parts_changed && !parts_only);
        self.overlay_sig = osig;
        let mut under: Vec<Rect> = bounds.clone();
        under.extend(self.overlay_bounds.iter().copied());
        // What a fading menu's kept pixels cover is under it too.
        if let Some((_, r)) = &self.motion.backing {
            under.push(*r);
        }
        // The caret's lines, when the caret alone changed in the text: a frosted menu takes a
        // new copy only when they are near it.
        let frosted = self
            .ui
            .popup
            .as_ref()
            .is_some_and(|p| p.root().glass().is_some());
        let caret_bands = bands
            .as_deref()
            .filter(|_| frosted)
            .map(|lines| self.band_rects(lines));
        if bands.is_some() && under.iter().any(|b| overlaps(*b, self.areas.text)) {
            bands = None;
            dirty[ti] = true;
        }
        let any_under_dirty = REGIONS.iter().any(|&r| {
            dirty[r.index()]
                && self
                    .areas
                    .region(r)
                    .is_some_and(|rr| under.iter().any(|b| overlaps(*b, rr)))
        });
        // A frosted menu keeps a blurred copy of what is under it, taken when it opens. What
        // is drawn there anew (text typed, scrolled or coloured under it, the caret's blink, a
        // new AI result, a resize, a dialog or Settings under it) makes it take a new one, and
        // the menu is drawn again over it. A frame that only lights another row of it does not.
        let glass_under = self.ui.popup.as_ref().and_then(crate::motion::glass_reach);
        let under_glass = glass_under.is_some_and(|reach| {
            self.full
                || (other_overlay_changed
                    && (self.ui.dialog.is_some() || self.ui.settings.is_some()))
                || REGIONS.iter().any(|&r| {
                    if !self.areas.region(r).is_some_and(|rr| overlaps(reach, rr)) {
                        return false;
                    }
                    match &caret_bands {
                        // Only the caret's lines changed there: the caret's blink or a step of it.
                        Some(lines) if r == Region::Text => {
                            lines.iter().any(|line| overlaps(reach, *line))
                        }
                        _ => dirty[r.index()],
                    }
                })
        });
        if under_glass && let Some(popup) = self.ui.popup.as_mut() {
            popup.under_changed();
        }
        let overlay_changed = overlay_changed || under_glass;
        // A menu on its way in: drawn alone over what was under it, or with everything else.
        let others = !bubbles.is_empty()
            || self.picture.is_some()
            || !toasts.is_empty()
            || key_tip.is_some()
            || self.ui.dialog.is_some()
            || self.ui.settings.is_some()
            || self.ai_panel_open()
            || self.plan.is_some()
            || self.task.is_some()
            || parts_shown
            || self.mover.is_some()
            || self.importer.is_some()
            || self.note.is_some()
            || self.palette.open.is_some();
        let menu_frame = crate::motion::menu_frame(
            menus,
            self.motion.drawn,
            self.motion.backing.as_ref(),
            self.ui.popup.as_ref().map(crate::motion::popup_bounds),
            overlay_changed || any_under_dirty || self.full || others,
        );
        let overlay_changed = overlay_changed || menu_frame == crate::motion::MenuFrame::Whole;
        let draw_overlays = !bounds.is_empty() && (overlay_changed || any_under_dirty || self.full);
        let keep_settings = self.ui.settings.is_some() && !draw_overlays;
        if keep_settings {
            self.motion.anim.keep_group(crate::motion::SETTINGS);
        }
        let keep_rows =
            menus.is_some() && !draw_overlays && menu_frame != crate::motion::MenuFrame::Alone;
        if keep_rows {
            self.motion.anim.keep_group(crate::motion::ROWS);
        }
        if overlay_changed || any_under_dirty {
            for r in REGIONS {
                if let Some(rr) = self.areas.region(r)
                    && under.iter().any(|b| overlaps(*b, rr))
                {
                    dirty[r.index()] = true;
                }
            }
        }
        // Visual editing: the open block's text is drawn over the page, so a new page frame
        // draws the text again.
        let visual_box = self
            .areas
            .preview
            .filter(|_| self.visual_on())
            .and_then(|page| self.visual_box(page));
        if self.visual_on() && dirty[Region::Preview.index()] {
            dirty[ti] = true;
        }
        if dirty[ti] {
            bands = None;
        }
        self.overlay_bounds = bounds;
        if self.ui.dialog.is_none() {
            self.overlay_hits.clear();
        }

        // Draw.
        let maximized = self.maximized;
        let (hover, pressed) = (self.ui.hover, self.ui.pressed);
        let ds = DrawState {
            dark: pal.dark,
            caret: self.text_focused() && self.focused && self.ui.caret_on,
            band: true,
            whitespace: self.docs.whitespace,
            vbar_active: hover == Some(Hit::ScrollBar(Scroller::Text))
                || matches!(
                    self.ui.drag,
                    Some(Drag::Thumb {
                        target: Scroller::Text,
                        ..
                    })
                ),
            other: false,
            arrow_right: !self.docs.other_left,
            hbar_active: hover == Some(Hit::ScrollBar(Scroller::TextH))
                || matches!(
                    self.ui.drag,
                    Some(Drag::Thumb {
                        target: Scroller::TextH,
                        ..
                    })
                ),
        };
        let page_bar_active = hover == Some(Hit::ScrollBar(Scroller::Page))
            || matches!(
                self.ui.drag,
                Some(Drag::Thumb {
                    target: Scroller::Page,
                    ..
                })
            );
        let mut damage = Vec::new();
        // Settings opened from the task window hides it until Settings closes.
        let task_shown = self.task_is_open();
        {
            let mut p = Painter::new(&mut self.screen, &mut self.gfx, self.scale);
            // A fade over frosted chrome mixes as the compositor shows it.
            p.set_frost_key(self.frost.key().copied());
            let mut order = REGIONS.to_vec();
            if visual_box.is_some() || self.visual.is_some() {
                order.retain(|&r| r != Region::Preview);
                let at = order.iter().position(|&r| r == Region::Text).unwrap_or(0);
                order.insert(at, Region::Preview);
            }
            for r in order {
                if !dirty[r.index()] {
                    // A region drawn by nothing this frame: what its groups hold goes on to
                    // its target instead of being taken for new next time (D1).
                    match r {
                        Region::Files if self.areas.files.is_some() => {
                            self.motion.anim.keep_group(crate::motion::SIDEBAR);
                        }
                        Region::Title => self.motion.anim.keep_group(crate::motion::TITLE),
                        _ => {}
                    }
                    continue;
                }
                let Some(rect) = self.areas.region(r) else {
                    continue;
                };
                damage.push(p.dev_rect(rect));
                let hits = &mut self.hits[r.index()];
                hits.clear();
                let old = p.clip(rect);
                let mut c = Ctx {
                    p: &mut p,
                    pal: &pal,
                    hits,
                    hover,
                    pressed,
                };
                match r {
                    Region::Title => {
                        self.motion.anim.group(crate::motion::TITLE);
                        chrome::draw_title(
                            &mut c,
                            &self.docs,
                            &self.ui,
                            rect,
                            maximized,
                            &mut self.motion.anim,
                        );
                        self.motion.anim.ungroup();
                    }
                    Region::Bar => {
                        let bar = Rect::new(rect.x, rect.y, rect.w, crate::ui::BAR_H);
                        chrome::draw_bar(&mut c, &self.docs, &mut self.ui, bar, paint_theme);
                        let mut y = bar.bottom();
                        if let Some(state) = self.format {
                            let row = Rect::new(rect.x, y, rect.w, crate::format_bar::FORMAT_H);
                            crate::format_bar::draw(&mut c, &state, row);
                            y = row.bottom();
                        }
                        if self.ui.replace_open {
                            let strip = Rect::new(rect.x, y, rect.w, crate::ui::REPLACE_H);
                            chrome::draw_replace_strip(
                                &mut c,
                                &self.docs,
                                &mut self.ui,
                                strip,
                                paint_theme,
                            );
                            y = strip.bottom();
                        }
                        if self.docs.updates.bar().is_some() {
                            let under = Rect::new(rect.x, y, rect.w, view::BANNER_H);
                            chrome::draw_update_bar(
                                &mut c,
                                &self.docs,
                                under,
                                self.motion.banner_t[0],
                            );
                            y += crate::motion::banner_height(self.motion.banner_t[0]);
                        }
                        if self.docs.crash.is_some() {
                            let under = Rect::new(rect.x, y, rect.w, view::BANNER_H);
                            chrome::draw_crash_bar(&mut c, under, self.motion.banner_t[1]);
                            y += crate::motion::banner_height(self.motion.banner_t[1]);
                        }
                        if !self.docs.stale.is_empty() {
                            let under = Rect::new(rect.x, y, rect.w, view::BANNER_H);
                            chrome::draw_stale_bar(
                                &mut c,
                                under,
                                self.docs.stale.len(),
                                self.docs.prefs.stale_days,
                                self.motion.banner_t[2],
                            );
                            y += crate::motion::banner_height(self.motion.banner_t[2]);
                        }
                        if let Some((name, to)) = self.docs.rename_bar() {
                            let under = Rect::new(rect.x, y, rect.w, view::BANNER_H);
                            let to = to
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            chrome::draw_rename_bar(
                                &mut c,
                                under,
                                &name,
                                &to,
                                self.motion.banner_t[3],
                            );
                            y += crate::motion::banner_height(self.motion.banner_t[3]);
                        }
                        if let Some(bar) = &self.ai.bar {
                            let under = Rect::new(rect.x, y, rect.w, view::ai_bar_h(rect.w));
                            chrome::draw_ai_bar(&mut c, bar, under);
                        }
                    }
                    Region::Files => {
                        self.motion.anim.group(crate::motion::SIDEBAR);
                        let face = self.ui.pane_face();
                        let ring = self.ui.pane_cursor.map(|i| {
                            let target = f32::from(self.ui.pane_focus.ring_visible(face));
                            let t = self.motion.anim.value_from(
                                ("pane-focus", face),
                                0.0_f32,
                                target,
                                mdshared_ui::anim::document::HOVER,
                            );
                            (i, t)
                        });
                        if self.ui.outline.on {
                            crate::outline::draw(&mut c, &self.docs, &mut self.ui, rect, ring);
                        } else if self.ui.library.on {
                            let ready = self.plan_parked.as_ref().map(|p| p.plan.notes().len());
                            crate::library_pane::draw(
                                &mut c,
                                &self.docs,
                                &mut self.ui,
                                rect,
                                ready,
                            );
                        } else {
                            panes::draw_files(
                                &mut c,
                                &self.docs,
                                &mut self.ui,
                                rect,
                                &mut self.motion.anim,
                                ring,
                            );
                        }
                        self.motion.anim.ungroup();
                    }
                    Region::Text => match self.docs.active() {
                        None => overlays::draw_empty(&mut c, &self.docs, rect),
                        Some(i) => {
                            let doc = &mut self.docs.tabs[i];
                            times.paint = if visual_box.is_some() {
                                // The box can be scrolled partly out of the page: its text
                                // stays inside the page, off the bars around it.
                                if let Some(page) = self.areas.preview {
                                    c.p.clip(page);
                                }
                                // The open block's text sits on the box's tint, not the page.
                                let boxed = Palette {
                                    page: visual::box_fill(c.pal),
                                    ..*c.pal
                                };
                                let mut bc = chrome::Ctx {
                                    p: &mut *c.p,
                                    pal: &boxed,
                                    hits: &mut *c.hits,
                                    hover: c.hover,
                                    pressed: c.pressed,
                                };
                                self.view.draw(&mut bc, doc, rect, &ds, None)
                            } else {
                                self.view.draw(&mut c, doc, rect, &ds, None)
                            };
                        }
                    },
                    Region::Minimap | Region::MinimapOther => {
                        let pane = usize::from(r == Region::MinimapOther);
                        let hit = if pane == 0 {
                            Hit::Minimap
                        } else {
                            Hit::MinimapOther
                        };
                        let other_left = self.docs.other_left;
                        let (map_cache, plan) = (&mut self.map_cache[pane], &self.map_plan[pane]);
                        let drag = self.ui.drag;
                        let look = |hot: bool| minimap::Look {
                            hot,
                            keyboard: pane == 0,
                            right_line: pane == 1 && other_left,
                            hit,
                        };
                        // The second pane of a document shown twice draws from its second view.
                        let drawn = self.docs.with_pane(pane, |doc| {
                            let hot = hover == Some(hit)
                                || matches!(drag, Some(Drag::Minimap { doc: d, slot, .. })
                                    if d == doc.id
                                        && doc.ready().is_some_and(|r| r.view.slot == slot));
                            let ready = doc.ready().map(|r| (r, doc.id, doc.revision));
                            minimap::draw(&mut c, map_cache, ready, plan.as_ref(), rect, look(hot));
                        });
                        if drawn.is_none() {
                            let hot = hover == Some(hit);
                            minimap::draw(&mut c, map_cache, None, plan.as_ref(), rect, look(hot));
                        }
                    }
                    Region::Preview => {
                        let painted = crate::preview_pane::draw(
                            &mut c,
                            self.preview.as_ref(),
                            &self.docs,
                            rect,
                            page_bar_active,
                        );
                        if let Some(pane) = self.preview.as_mut() {
                            pane.frame_painted(painted.then_some(rect));
                        }
                        if let Some(b) = visual_box {
                            c.p.frame(b, 6.0, visual::box_fill(&pal), pal.accent);
                        }
                    }
                    Region::Status => status::draw(&mut c, &self.docs, rect),
                    Region::Results => crate::results::draw(&mut c, &mut self.ui, rect),
                    Region::Other => {
                        if self.docs.pane1().is_some() {
                            // The pane without the keyboard: no caret, and one hit for all
                            // of it instead of the text's own.
                            let (px, left) = (c.p.px(), self.docs.other_left);
                            let inner = crate::ui::split_inner(
                                rect,
                                left,
                                px,
                                self.areas.minimap_other.is_some(),
                            );
                            let quiet = view::DrawState {
                                caret: false,
                                band: false,
                                vbar_active: hover == Some(Hit::ScrollBar(Scroller::OtherText))
                                    || matches!(
                                        self.ui.drag,
                                        Some(Drag::Thumb {
                                            target: Scroller::OtherText,
                                            ..
                                        })
                                    ),
                                hbar_active: hover == Some(Hit::ScrollBar(Scroller::OtherTextH))
                                    || matches!(
                                        self.ui.drag,
                                        Some(Drag::Thumb {
                                            target: Scroller::OtherTextH,
                                            ..
                                        })
                                    ),
                                other: true,
                                arrow_right: left,
                                ..ds
                            };
                            let view = &mut self.view;
                            self.docs
                                .with_pane(1, |doc| view.draw(&mut c, doc, inner, &quiet, None));
                            let x = if left { rect.right() - px } else { rect.x };
                            // With a minimap beside it that draws the line, where the panes
                            // part, itself.
                            if self.areas.minimap_other.is_none() || !left {
                                c.p.fill(Rect::new(x, rect.y, px, rect.h), pal.line);
                            }
                            // One hit for the pane, under its scrollbars.
                            c.hits.insert(0, (Hit::Other, rect));
                        }
                    }
                }
                p.restore(old);
                // The chrome lets the backdrop through: its pixels are marked for the present.
                if self.frost.key().is_some() && crate::frost::frosted(r) {
                    mdshared_ui::frost::mark(p.bmp, p.dev_rect(rect));
                }
            }
            if self.frost.key().is_some() {
                self.frost.areas.clear();
                for r in REGIONS {
                    if let Some(rect) = self.areas.region(r).filter(|_| crate::frost::frosted(r)) {
                        let d = p.dev_rect(rect);
                        let u = |v: i32| v.max(0) as usize;
                        self.frost.areas.push((u(d.0), u(d.1), u(d.2), u(d.3)));
                    }
                }
            }
            if let (Some(lines), Some(i)) = (&bands, self.docs.active()) {
                let rect = self.areas.text;
                let doc = &mut self.docs.tabs[i];
                let area = view::text_area(doc, rect);
                let m = self.view.metrics(self.scale);
                let top = doc.ready().map_or(0.0, |r| r.view.top);
                for &line in lines {
                    // Its row: in a comparison the gaps put lines on later rows (F7).
                    let row = doc.ready().map_or(line, |r| r.row_of_line(line));
                    let y0 = (area.y * self.scale).round()
                        + metrics::line_y(row, top, m.line_h).round() as f32;
                    let band = Rect::new(
                        area.x,
                        y0 / self.scale,
                        area.w,
                        m.line_h as f32 / self.scale,
                    );
                    let old = p.clip(band);
                    let clip = p.clip(area);
                    let mut c = Ctx {
                        p: &mut p,
                        pal: &pal,
                        hits: &mut Vec::new(),
                        hover,
                        pressed,
                    };
                    times.paint += self.view.draw(&mut c, doc, rect, &ds, Some(&[line]));
                    let (x0, y0, x1, y1) = p.dev_rect(band);
                    let (ax0, ay0, ax1, ay1) = p.dev_rect(area);
                    let d = (x0.max(ax0), y0.max(ay0), x1.min(ax1), y1.min(ay1));
                    if d.0 < d.2 && d.1 < d.3 {
                        damage.push(d);
                    }
                    p.restore(clip);
                    p.restore(old);
                }
            }
            if parts_only && let Some(card) = self.parts_review.as_mut() {
                let caret = self.ui.caret_on;
                for rect in crate::parts_draw::redraw_inside(&mut p, &pal, card, w, h, caret)
                    .into_iter()
                    .flatten()
                {
                    damage.push(p.dev_rect(rect));
                }
            } else if draw_overlays {
                // The language list stands above the status bar's language field, when it shows.
                let anchor = self
                    .palette
                    .open
                    .as_ref()
                    .filter(|p| p.anchored)
                    .and_then(|_| {
                        // `hit_rect`, by field: the painter holds the screen.
                        self.hits
                            .iter()
                            .flatten()
                            .find(|(h, _)| *h == Hit::StatusLanguage)
                            .map(|(_, r)| *r)
                    });
                let mut c = Ctx {
                    p: &mut p,
                    pal: &pal,
                    hits: &mut self.overlay_hits,
                    hover,
                    pressed,
                };
                c.hits.clear();
                if let Some(d) = self.ui.dialog.as_mut() {
                    match &self.ui.results.replace.confirm {
                        Some(cf) if crate::replace_ui::is_confirm(d.kind) => {
                            crate::replace_ui::draw_confirm(
                                &mut c,
                                cf,
                                d,
                                w,
                                h,
                                self.ui.dlg_hover_row,
                            )
                        }
                        _ => overlays::draw_dialog(
                            &mut c,
                            &self.docs,
                            &self.macros.named,
                            &mut self.ui.runs,
                            d,
                            w,
                            h,
                            self.ui.dlg_hover_row,
                        ),
                    }
                    d.drawn = true;
                }
                if let (Some(f), Some(t)) = (self.ui.settings.as_mut(), settings_t) {
                    let window = Rect::new(0.0, 0.0, w, h);
                    let under = crate::settings_entrance::backing(c.p, f, window, t);
                    if t > 0.0 {
                        self.motion.anim.group(crate::motion::SETTINGS);
                        f.draw_animated(
                            c.p,
                            &pal,
                            window,
                            self.ui.caret_on,
                            &mut self.motion.anim,
                            crate::motion::SETTINGS,
                        );
                        self.motion.anim.ungroup();
                    }
                    if let Some(under) = under {
                        crate::settings_entrance::fade(c.p, &pal, &under, t);
                    }
                }
                if let Some(popup) = self.ui.popup.as_mut() {
                    let room = menu_room(self.areas.title, w, h);
                    crate::motion::draw_popup(
                        c.p,
                        &pal,
                        popup,
                        room,
                        menus,
                        self.ui.mouse,
                        &mut self.motion.backing,
                        false,
                        &mut self.motion.anim,
                    );
                }
                for (b, t, .., up) in &toasts {
                    let at = c.p.offset(0.0, -up);
                    if *t >= 1.0 {
                        b.draw(c.p, &pal, None);
                    } else {
                        b.draw_presence(c.p, &pal, *t, None);
                    }
                    c.p.restore_offset(at);
                }
                if let Some((tip, t)) = &key_tip {
                    if *t >= 1.0 {
                        tip.draw(c.p, &pal);
                    } else {
                        tip.draw_presence(c.p, &pal, *t);
                    }
                }
                for (b, t) in &bubbles {
                    if *t >= 1.0 {
                        b.draw(c.p, &pal);
                    } else {
                        b.draw_presence(c.p, &pal, *t);
                    }
                }
                // Settings opened over a card or a review hides it until Settings closes, as the
                // task window and the filing review are hidden (`plan_is_open`, `ai_panel_open`).
                let cards_shown = self.ui.settings.is_none();
                if let Some(plan) = self.plan.as_mut().filter(|_| cards_shown) {
                    plan.draw(c.p, &pal, w, h, self.ui.caret_on);
                }
                if let Some(card) = self.parts_review.as_mut().filter(|_| parts_shown) {
                    crate::parts_draw::draw(c.p, &pal, card, w, h, self.ui.caret_on);
                } else if let Some(s) = self.task.as_mut().filter(|_| task_shown) {
                    let waiting = self.task_answer.is_some() || self.task_probing;
                    match self.notes_plan.as_mut().filter(|card| card.shown) {
                        Some(card) => {
                            crate::notes_plan_draw::draw(c.p, &pal, card, s, w, h, self.ui.caret_on)
                        }
                        None => {
                            crate::task_draw::draw(c.p, &pal, s, w, h, self.ui.caret_on, waiting);
                            if let Some((tip, t, _)) = &task_tip {
                                if *t >= 1.0 {
                                    tip.draw(c.p, &pal);
                                } else {
                                    tip.draw_presence(c.p, &pal, *t);
                                }
                            }
                        }
                    }
                }
                if let Some(card) = self.mover.as_mut().filter(|_| cards_shown) {
                    card.draw(c.p, &pal, w, h);
                }
                if let Some(card) = self.importer.as_mut().filter(|_| cards_shown) {
                    card.draw(c.p, &pal, w, h, self.ui.caret_on);
                }
                if let Some(card) = self.note.as_mut().filter(|_| cards_shown) {
                    card.draw(c.p, &pal, w, h);
                }
                // Last, over everything.
                if self.ai.panel.is_some() && cards_shown {
                    let split = matches!(
                        &self.ai.panel,
                        Some(crate::ai::Panel::Instruction(i)) if i.split.is_some()
                    );
                    crate::ai_ui::draw(
                        c.p,
                        &pal,
                        &mut self.ai,
                        if split {
                            &self.docs.ai_split_prompts
                        } else {
                            &self.docs.ai_prompts
                        },
                        w,
                        h,
                        self.ui.caret_on,
                    );
                }
                if let Some(p) = self.palette.open.as_mut() {
                    let (window, title) = crate::palette::placement(p, anchor, w, h);
                    // It pops in as a menu does, over its own presence bounds.
                    p.palette.draw_presence(
                        c.p,
                        &pal,
                        window,
                        title,
                        self.ui.caret_on,
                        self.motion.palette_t,
                    );
                    if let Some(note) = &p.note {
                        crate::palette::draw_note(c.p, &pal, p.palette.rect(), note);
                    }
                    // The status field may have moved when the status region was drawn.
                    if let Some(bounds) = self.overlay_bounds.last_mut() {
                        let actual = p.palette.presence_bounds();
                        if *bounds != actual {
                            damage.push(c.p.dev_rect(actual));
                            *bounds = actual;
                        }
                    }
                    // An edit menu placed by this draw: its pixels go out now, and what it
                    // covers is under the palette from the next frame on.
                    if let Some(menu) = p.palette.edit_menu_bounds()
                        && !self.overlay_bounds.contains(&menu)
                    {
                        damage.push(c.p.dev_rect(menu));
                        let at = self.overlay_bounds.len().saturating_sub(1);
                        self.overlay_bounds.insert(at, menu);
                    }
                }
                // A picture of the preview opened whole: over everything (D-345).
                if let Some(view) = &self.picture {
                    crate::picture_view::draw(c.p, &pal, view, w, h, self.scale);
                }
            } else if menu_frame == crate::motion::MenuFrame::Alone
                && let Some(popup) = self.ui.popup.as_mut()
            {
                // Only the menus moved: what was under them goes back, and they are drawn on it.
                if let Some((under, _)) = &self.motion.backing {
                    under.restore(p.bmp);
                    damage.push(under.rect());
                }
                let room = menu_room(self.areas.title, w, h);
                crate::motion::draw_popup(
                    &mut p,
                    &pal,
                    popup,
                    room,
                    menus,
                    self.ui.mouse,
                    &mut self.motion.backing,
                    true,
                    &mut self.motion.anim,
                );
            }
        }
        if dirty[ti] || bands.is_some() {
            self.caret_line = caret_line;
        }
        self.motion.drawn = menus;
        if !menus.is_some_and(|m| m.moving()) {
            self.motion.backing = None;
        }
        if self.blend_theme_frame() {
            // The blend touches the screen, not just the regions that drew into it.
            damage.clear();
            damage.push((0, 0, self.screen.width as i32, self.screen.height as i32));
        }
        // No inventory is needed for a partially initialized frame.
        self.painted_overlays = self.overlay_mask();
        // Where the draw placed a rename's menu, for the next frame to compare against.
        self.parts_frame = parts_frame.map(|(tick, rename, row_menu)| {
            let menu = self
                .parts_review
                .as_ref()
                .and_then(|c| c.rename.as_ref())
                .and_then(|e| e.input.edit_menu_bounds());
            (tick, rename.map(|(caret, _)| (caret, menu)), row_menu)
        });
        self.drawn_theme_choice = paint_theme;
        self.frames = self.frames.saturating_add(1);
        self.motion.due = self.motion.anim.end_frame();
        if let Some(due) = self.motion.sidebar_due.update(
            &self.motion.anim,
            crate::motion::SIDEBAR,
            self.areas.files.is_some() && !dirty[Region::Files.index()],
        ) {
            self.motion.due = Some(self.motion.due.map_or(due, |at| at.min(due)));
        }
        if let Some(due) = self.motion.title_due.update(
            &self.motion.anim,
            crate::motion::TITLE,
            !dirty[Region::Title.index()],
        ) {
            self.motion.due = Some(self.motion.due.map_or(due, |at| at.min(due)));
        }
        if let Some(due) = self.motion.settings_due.update(
            &self.motion.anim,
            crate::motion::SETTINGS,
            keep_settings,
        ) {
            self.motion.due = Some(self.motion.due.map_or(due, |at| at.min(due)));
        }
        if let Some(due) =
            self.motion
                .rows_due
                .update(&self.motion.anim, crate::motion::ROWS, keep_rows)
        {
            self.motion.due = Some(self.motion.due.map_or(due, |at| at.min(due)));
        }
        self.full = false;
        times.compose = t1.elapsed().saturating_sub(times.paint);
        times.rows = damage.iter().map(|d| (d.3 - d.1).max(0) as u32).sum();
        (damage, times)
    }

    /// Selects the active file in the Files tree when it changes.
    fn follow_active_file(&mut self) {
        let active = self.docs.active_doc().and_then(|d| d.path.clone());
        if active == self.last_active {
            return;
        }
        self.last_active = active.clone();
        self.pending_files_reveal = None;
        if let Some(path) = active {
            if self.ui.tree.visible(&path).is_none() && self.ui.tree.expand_towards(&path) {
                self.pending_files_reveal = Some(disk_scan::FilesReveal {
                    path: path.clone(),
                    navigation: self.docs.navigation_revision,
                    scroll: self.ui.panes.files_scroll,
                });
                self.workflow_refresh_files();
            }
            self.scroll_to_active_file(&path);
        }
    }

    fn scroll_to_active_file(&mut self, path: &Path) {
        if let Some(i) = self.ui.tree.visible(path) {
            let top = i as f32 * panes::ROW;
            let view = self.ui.panes.files_view;
            let s = &mut self.ui.panes.files_scroll;
            if view > 0.0 && (top < *s || top + panes::ROW > *s + view) {
                *s = (top - view / 3.0).max(0.0);
            }
        }
    }

    /// Tells the window where the maximize button is, so that Windows 11 shows the snap-layouts
    /// flyout over it (`None` while a dialog, the palette or the settings cover the title row).
    /// Called after every frame: after a resize, a maximize or restore and a change of scale the
    /// next frame lays the title out again, and nothing is sent when the rectangle is the same.
    fn sync_snap(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let covered = self.ui.dialog.is_some()
            || self.palette_open()
            || self.ai_panel_open()
            || self.plan_is_open()
            || self.parts_review_open()
            || self.ui.settings.is_some();
        let margin = self.shadow.as_ref().map_or(0, |s| s.margin()) as f32 / self.scale;
        let rect = chrome::snap_button_rect(self.areas.title, margin, self.maximized, covered);
        let key = rect.map(|r| {
            (
                (r.x * self.scale).round() as i32,
                (r.y * self.scale).round() as i32,
                (r.w * self.scale).round() as i32,
                (r.h * self.scale).round() as i32,
            )
        });
        if self.snap_sent != Some(key) {
            self.snap_sent = Some(key);
            mdshared_ui::snap::set_maximize_button_rect(window, rect);
        }
    }

    fn draw(&mut self) {
        let (mut damage, mut times) = self.compose();
        self.sync_snap();
        if std::mem::take(&mut self.expose) {
            damage = vec![(0, 0, self.screen.width as i32, self.screen.height as i32)];
        }
        let t = Instant::now();
        if !damage.is_empty() {
            times.copy = self.present(&damage);
        }
        times.present = t.elapsed().saturating_sub(times.copy);
        if !damage.is_empty() {
            self.trace.frame(&times);
        }
        if (self.steps.is_some() || self.type_steps.is_some()) && self.settled && !damage.is_empty()
        {
            self.step_times.push(times);
        }
        self.crash_context();
        let title = strings::window_title(self.docs.active_doc().map(|d| d.title()).as_deref());
        if title != self.last_title {
            if let Some(w) = &self.window {
                w.set_title(&title);
            }
            self.last_title = title;
        }
        // macOS: the dot in the close button while any tab has unsaved changes.
        let edited = mdshared_ui::chrome::NATIVE_FRAME && !self.docs.modified_ids().is_empty();
        if edited != self.last_edited {
            if let Some(w) = &self.window {
                mdshared_ui::window::set_edited(w, edited);
            }
            self.last_edited = edited;
        }
        if self.first {
            self.first = false;
            self.trace.stage("first frame presented hidden");
            if let Some(w) = &self.window {
                w.set_visible(true);
                // Showing a window raises it, so a test run's window is sent under the others
                // again (winit skips a level that has not changed, hence Normal first).
                if self.args.behind {
                    w.set_window_level(WindowLevel::Normal);
                    w.set_window_level(WindowLevel::AlwaysOnBottom);
                }
            }
            self.trace.stage("window shown");
            // The first frame went to a hidden window, which shows nothing: send it again.
            let whole = (0, 0, self.screen.width as i32, self.screen.height as i32);
            self.present(&[whole]);
            self.trace
                .line(&format!("first frame after {:.1} ms", self.trace.since()));
            // That the notes pane showed in that frame, and what it held: on a launch the
            // library is first read on the first tick after it, and "notes pane listed" says
            // when its rows came (`tools/compare-builds.py`, `MDEDIT_NOTES`; F19).
            if self.ui.panes.files && self.ui.library.on {
                self.trace.line(&format!(
                    "notes pane at first frame: {} rows, {} notes in {} groups",
                    self.ui.library.rows.len(),
                    self.docs.library.entries().count(),
                    self.docs.library.groups.len()
                ));
            }
            self.trace.memory("first frame");
            #[cfg(windows)]
            if self.trace.on
                && let Some(w) = &self.window
            {
                self.trace.line(&frame_report(w));
            }
            if let Some(ms) = self.args.exit_after_ms {
                self.exit_due = Some(Instant::now() + Duration::from_millis(ms));
            }
            // Later than the first frame: the desktop has not told the window its screen yet.
            if self.args.run.is_some() {
                self.run_due = Some(Instant::now() + RUN_DELAY);
            }
        }
    }

    /// Copies the damaged rectangles to the window and presents them. Returns the copy time.
    fn present(&mut self, damage: &[(i32, i32, i32, i32)]) -> Duration {
        let Some(surface) = self.surface.as_mut() else {
            return Duration::ZERO;
        };
        let (w, h) = (self.screen.width, self.screen.height);
        // The surface is the content plus the shadow's margin on every side (0 without one:
        // everything below is then as it always was).
        let m = self.shadow.as_ref().map_or(0, |s| s.margin());
        let (sw, sh) = (w + 2 * m, h + 2 * m);
        if surface
            .resize(NonZeroU32::new(sw).unwrap(), NonZeroU32::new(sh).unwrap())
            .is_err()
        {
            return Duration::ZERO;
        }
        let Ok(mut buffer) = surface.buffer_mut() else {
            return Duration::ZERO;
        };
        let t = Instant::now();
        // The back buffer holds the previous frame only when its age is exactly 1. softbuffer's
        // Wayland backend swaps two buffers (age 2 in steady state) and a resized buffer keeps
        // its age, so any other age means stale pixels: copy and present the whole frame. On
        // Windows the age is only 0 or 1, so nothing changes there.
        let age = buffer.age();
        let mut whole = age != 1;
        // The margin is painted when this buffer's one is stale (a new size, scale, focus or
        // margin: both buffers, one frame each); the compositor then gets the whole surface.
        let margin_painted = self
            .shadow
            .as_mut()
            .is_some_and(|s| s.paint_frame(&mut buffer, sw, sh, age));
        let clamp = |d: &(i32, i32, i32, i32)| {
            let x0 = d.0.clamp(0, w as i32) as usize;
            let x1 = d.2.clamp(0, w as i32) as usize;
            let y0 = d.1.clamp(0, h as i32) as usize;
            let y1 = d.3.clamp(0, h as i32) as usize;
            (x0, y0, x1, y1)
        };
        let stride = w as usize;
        let (surface_stride, m) = (sw as usize, m as usize);
        // Both are BGRX in memory. The content's alpha byte is always 255 (the blit to a plain
        // window ignores it; the client-drawn margin needs it). A content row lands `m` rows down
        // and `m` columns in.
        let screen = &self.screen;
        let frost = &self.frost;
        let copy = |buffer: &mut [u32], (x0, y0, x1, y1): (usize, usize, usize, usize)| {
            let bytes: &mut [u8] = bytemuck::cast_slice_mut(buffer);
            for y in y0..y1 {
                let (a, b) = ((y * stride + x0) * 4, (y * stride + x1) * 4);
                let to = ((y + m) * surface_stride + x0 + m) * 4;
                bytes[to..to + (b - a)].copy_from_slice(&screen.pixels[a..b]);
            }
            // A frosted chrome: the flat colour is taken out of its marked pixels, in the
            // window's copy only (the bitmap keeps what was drawn).
            if let Some(key) = frost.key() {
                for area in &frost.areas {
                    if let Some(r) = mdshared_ui::frost::overlap((x0, y0, x1, y1), *area) {
                        let r = (r.0 + m, r.1 + m, r.2 + m, r.3 + m);
                        mdshared_ui::frost::key_out(key, buffer, surface_stride, r);
                    }
                }
            }
        };
        whole |= margin_painted;
        let rects: Vec<softbuffer::Rect> = if whole {
            // Content: the whole bitmap when the buffer is stale, else only the damage (the buffer
            // holds the last frame); the margin changes only when it was just painted.
            if age != 1 {
                copy(&mut buffer, (0, 0, w as usize, h as usize));
            } else {
                for d in damage {
                    copy(&mut buffer, clamp(d));
                }
            }
            vec![softbuffer::Rect {
                x: 0,
                y: 0,
                width: NonZeroU32::new(sw).unwrap(),
                height: NonZeroU32::new(sh).unwrap(),
            }]
        } else {
            damage
                .iter()
                .filter_map(|d| {
                    let r = clamp(d);
                    copy(&mut buffer, r);
                    Some(softbuffer::Rect {
                        x: (r.0 + m) as u32,
                        y: (r.1 + m) as u32,
                        width: NonZeroU32::new((r.2 - r.0) as u32)?,
                        height: NonZeroU32::new((r.3 - r.1) as u32)?,
                    })
                })
                .collect()
        };
        // The rounded corners are cut out of the content just copied: only the corner squares the
        // copied rectangles touch are redone (all four after a whole copy). Nothing without
        // rounding.
        if let Some(s) = self.shadow.as_ref().filter(|s| s.rounds()) {
            let touched: Vec<_> = damage.iter().map(&clamp).collect();
            // A margin painted again (focus, scale) changed the shadow under the corners too.
            let all = age != 1 || margin_painted;
            s.paint_corners(
                &mut buffer,
                sw,
                sh,
                &self.screen.pixels,
                (!all).then_some(&touched[..]),
            );
        }
        let copied = t.elapsed();
        if buffer.present_with_damage(&rects).is_ok() {
            self.frame_presented();
        }
        copied
    }

    fn frame_presented(&mut self) {
        if let Some(pane) = self.preview.as_mut() {
            pane.frame_presented();
        }
        if let Some(dialog) = self.ui.dialog.as_mut() {
            dialog.presented = dialog.drawn;
        }
    }

    // ---- hit testing -------------------------------------------------------------------------

    fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        // The palette, the AI panels and the plan screen do their own hit testing.
        if self.palette_open() || self.ai_panel_open() || self.plan_is_open() {
            return None;
        }
        if self.ui.dialog.is_some() {
            return self
                .overlay_hits
                .iter()
                .rev()
                .find(|(_, r)| r.contains(x, y))
                .map(|(h, _)| *h);
        }
        // The panel's top edge is a strip across the seam between the text and the panel.
        if let Some(r) = self.areas.results
            && x >= r.x
            && x < r.right()
            && y >= r.y - 2.0
            && y < r.y + 3.0
        {
            return Some(Hit::ResultsEdge);
        }
        // The line between two panes is not drawn by a region: it is where the layout says.
        if let (Some(d), true) = (
            self.areas.divider,
            self.areas.other.is_some() || self.areas.preview.is_some(),
        ) && d.grab(self.areas.text.y, self.areas.text.h).contains(x, y)
        {
            return Some(Hit::Divider);
        }
        for r in REGIONS {
            if let Some(h) = self.hits[r.index()]
                .iter()
                .rev()
                .find(|(_, rr)| rr.contains(x, y))
            {
                return Some(h.0);
            }
        }
        None
    }

    fn hit_rect(&self, hit: Hit) -> Option<Rect> {
        self.hits
            .iter()
            .chain(std::iter::once(&self.overlay_hits))
            .flat_map(|v| v.iter())
            .find(|(h, _)| *h == hit)
            .map(|(_, r)| *r)
    }

    fn edge_at(&self, x: f32, y: f32) -> Option<ResizeDirection> {
        // macOS resizes the window itself (`chrome::NATIVE_FRAME`).
        if self.maximized || self.window.is_none() || mdshared_ui::chrome::NATIVE_FRAME {
            return None;
        }
        self.resize_band(x, y)
    }

    /// The resize direction at the point for a restored window, without asking the window.
    ///
    /// The band is 8 px wide, and a vertical scrollbar at the window's right edge (the text, the
    /// second pane or the results panel with no minimap beside it) has its thumb 3 to 11 px from
    /// that edge: the east band over such a track shrinks to the outermost [`SCROLLBAR_EDGE`] px,
    /// which the thumb never covers, so the bar can be grabbed and the edge still resizes. The
    /// corners keep their full band.
    fn resize_band(&self, x: f32, y: f32) -> Option<ResizeDirection> {
        let (w, h) = self.logical();
        let dir = mdshared_ui::window::edge_at(x, y, w, h);
        if dir == Some(ResizeDirection::East)
            && x < w - SCROLLBAR_EDGE
            && matches!(
                self.hit_at(x, y),
                Some(Hit::ScrollBar(
                    Scroller::Text | Scroller::OtherText | Scroller::Results | Scroller::Page
                ))
            )
        {
            return None;
        }
        dir
    }

    fn set_cursor(&mut self, c: CursorIcon) {
        let c = if self.picture_open() {
            CursorIcon::Default
        } else {
            c
        };
        if c != self.cursor {
            self.cursor = c;
            if let Some(w) = &self.window {
                w.set_cursor(c);
            }
        }
    }

    // ---- session -----------------------------------------------------------------------------

    /// What the session file holds, as a hash.
    fn session_sig(&self) -> u64 {
        sig((
            (self.docs.paths(), self.docs.pins(), &self.session.unsaved),
            (self.docs.active_among_paths(), self.split_state()),
            self.docs.recents.paths(),
            (!self.theme_from_args).then_some(self.docs.theme),
            (self.args.zoom.is_none()).then_some(self.docs.zoom),
            (
                self.docs.whitespace || self.args.whitespace,
                self.docs.wrap || self.args.wrap,
                self.docs.minimap || self.args.minimap,
            ),
            self.ui.panes.files,
            (self.ui.panes.files_w.round() as u32, self.session.results_h),
            (
                &self.docs.folder,
                self.docs.marks.version,
                self.docs.places.version,
            ),
            (&self.session.geometry, &self.session.window_state),
            (
                self.docs.check_updates,
                self.session.update_checked,
                self.docs.prefs.serialize(),
                self.session.corners.to_setting(),
            ),
            (
                (self.ui.match_case, self.ui.whole_word, self.ui.regex),
                self.ui.find_recall.items(),
                self.ui.replace_recall.items(),
                (self.ui.results.folder.text(), self.ui.results.kinds.text()),
            ),
        ))
    }

    /// The split view as the session keeps it: the second pane's file (a document without a
    /// file is not kept), its side and the share of the width.
    fn split_state(&self) -> Option<crate::session::Split> {
        let path = self.docs.tabs[self.docs.pane1()?].path.clone()?;
        Some(crate::session::Split::new(
            path,
            self.docs.other_left,
            self.docs.split_ratio,
        ))
    }

    /// Writes the session when it changed since the last write; not during a drag (the Files
    /// pane's width moves with it).
    fn persist_if_changed(&mut self) {
        if !self.save
            || self.session_path.is_none()
            || self.ui.drag.is_some()
            || self.history_worker.saves > 0
            || self.history_exit_bypass
        {
            return;
        }
        // A write that failed is tried again after a pause, not on every pass.
        if self.session_retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        // Backups of text that was saved, discarded or closed since the start are dropped. Not
        // once the exit has set the list to keep (it is final then).
        if !self.session.unsaved.is_empty() && !self.exit {
            let kept = self.docs.backups_needed(&self.session.unsaved);
            if kept.len() != self.session.unsaved.len() {
                self.session.unsaved = kept;
                self.save_session();
                return;
            }
        }
        // A retry that is due is made even when the state is back to what was last written (an
        // exit that was cancelled puts the old list back): it succeeds and is done, or it is due
        // again later. Never left in the past, where it would wake the loop at once on every pass
        // (audit 1 round 6).
        if self.session_retry.is_some() || self.session_sig() != self.saved_sig {
            self.save_session();
        }
    }

    /// When the event loop must wake next with nothing else to wake it: the timers, the next
    /// recovery look, the folder search, and a session write that failed (tried again then, also
    /// in a window left alone, audit 1 round 5).
    fn next_wake(&mut self, now: Instant) -> Option<Instant> {
        [
            self.timers(now),
            self.recover_due,
            self.results_due,
            self.session_retry
                .filter(|_| self.history_worker.saves == 0 && !self.history_exit_bypass),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Where unsaved text is kept between runs: `backup` beside the session file.
    pub(crate) fn backup_dir(&self) -> Option<PathBuf> {
        let path = self.session_path.as_deref().filter(|_| self.save)?;
        backup_dir_of(path)
    }

    /// Writes the session; false when it could not be written (it is tried again later: the
    /// state written last is not taken as written, audit 1 round 4, #1).
    /// At exit: the session is written, and the recovery copies go, except those of text the
    /// session could not keep (its write failed): those stay for the next start.
    fn finish_session(&mut self, first: bool) {
        if self.history_exit_bypass {
            return;
        }
        let saved = self.save_session();
        self.recovery.finish(&self.docs, saved);
        if first && let Some(why) = self.library_opens_closing() {
            // A timed run can exit without going through the interactive close command.
            eprintln!("mdedit: the last note opens could not be kept: {why}");
        }
        if first && let Some(why) = self.task_rewrite_closing() {
            eprintln!("mdedit: the run record could not be updated: {why}");
        }
    }

    fn save_session(&mut self) -> bool {
        let Some(path) = self.session_path.clone().filter(|_| self.save) else {
            return true;
        };
        let split = self.split_state();
        let s = &mut self.session;
        s.tabs = self.docs.paths();
        s.pinned = self.docs.pins();
        s.active = self.docs.active_among_paths();
        s.active_tab = self.docs.active_pin();
        s.last_pinned = self.docs.last_pinned();
        s.seen = self.docs.seen();
        self.docs.focus_flush(Instant::now());
        s.focus = self.docs.focus();
        s.split = split;
        s.recent = self.docs.recents.clone();
        if !self.theme_from_args {
            s.theme = self.docs.theme;
        }
        if self.args.zoom.is_none() {
            s.zoom = self.docs.zoom;
        }
        if !self.args.whitespace {
            s.whitespace = self.docs.whitespace;
        }
        if !self.args.wrap {
            s.wrap = self.docs.wrap;
        }
        if !self.args.minimap {
            s.minimap = self.docs.minimap;
        }
        s.format_bar = self.docs.format_bar;
        s.check_updates = self.docs.check_updates;
        s.find_options = (self.ui.match_case, self.ui.whole_word, self.ui.regex);
        s.find_history = self.ui.find_recall.items().to_vec();
        s.replace_history = self.ui.replace_recall.items().to_vec();
        s.files = Some(self.ui.panes.files);
        s.pane = Some(self.ui.pane_face());
        s.files_w = Some(self.ui.panes.files_w.round() as u32);
        s.find_folder = self.ui.results.folder.text().to_string();
        s.find_kinds = self.ui.results.kinds.text().to_string();
        s.marks = self.docs.marks.snapshot(
            self.docs
                .tabs
                .iter()
                .filter_map(|d| Some((d.path.as_deref()?, d.ready()?.bookmarks.as_slice()))),
        );
        s.places = self.docs.places.snapshot(
            self.docs
                .tabs
                .iter()
                .filter_map(|d| Some((d.path.as_deref()?, d.ready()?.place()))),
        );
        s.folder = self.docs.folder.clone();
        if let Err(e) = s.save(&path) {
            eprintln!("mdedit: could not save the session: {e}");
            self.session_retry = Some(Instant::now() + SESSION_RETRY);
            return false;
        }
        self.session_retry = None;
        self.saved_sig = self.session_sig();
        true
    }
}

/// At the start: the recovery copies an earlier run left (`recovery`'s folder) and the backups the
/// last exit kept (`backups`, listed in `unsaved`) come back as tabs. Returns the tabs that read
/// their text once loaded, how many copies came back, and whether an entry of `unsaved` changed
/// (the caller writes the session at once then).
///
/// Which copy covers which backup is settled first ([`crate::recovery::cover`]: by draft id,
/// only when certain, only when the copy is the newer), then the copies come back, then the
/// backups. Nothing depends on the session being written afterwards: a copy and its backup name
/// the same draft id whatever the tabs are called (audit 1 round 4, #1).
fn bring_back(
    docs: &mut Docs,
    recovery: &mut crate::recovery::Recovery,
    unsaved: &mut [Unsaved],
    backups: Option<&Path>,
) -> (Vec<usize>, usize, bool) {
    let found = recovery.scan();
    let time = |u: &Unsaved| {
        let file = backups?.join(&u.file);
        std::fs::metadata(file).and_then(|m| m.modified()).ok()
    };
    let legacy = |u: &Unsaved| crate::recovery::legacy_draft(&backups?.join(&u.file), u);
    // Read only for a copy older than its backup: the same text means one draft, not two.
    let same_text = |f: &crate::recovery::Found, u: &Unsaved| {
        let Some(dir) = backups else { return false };
        let Ok(backup) = std::fs::read(dir.join(&u.file)) else {
            return false;
        };
        matches!(
            mdedit_core::recovery::read_checked(&f.file),
            Ok(Some((_, text))) if text.as_bytes() == backup.as_slice()
        )
    };
    let cover = crate::recovery::cover(&found, unsaved, time, legacy, same_text);
    let recovered = recovery.restore(docs, found);
    let covered: Vec<Option<DocId>> = cover
        .iter()
        .map(|c| c.and_then(|i| recovered.tabs[i]))
        .collect();
    // Unsaved text kept at the last exit comes back whatever "Restore tabs at start" says.
    let (mut restored, remapped) = match backups {
        Some(dir) => restore_unsaved(docs, unsaved, &covered, dir),
        None => (Vec::new(), false),
    };
    restored.extend(recovered.load.iter().copied());
    (restored, recovered.count, remapped)
}

/// Puts back the text that was unsaved when the window last closed, except where a recovery copy
/// has newer text of the same draft. Whatever "Restore tabs at start" says: closing never asks
/// about unsaved text, so it keeps it, and only tabs with nothing unsaved stay closed. Returns
/// the tabs that read their backup once loaded, and whether any entry changed.
///
/// `covered` has, for each entry, the tab of the recovery copy that covers it. That tab keeps the
/// backup as its fallback until the copy's text is in (audit 1 round 4, #2). Each entry is made
/// to describe the tab it stands for (its file, number and draft id), so the session keeps
/// naming its backup until the text is saved or discarded. A file tab already taking a copy's
/// text never has it replaced by a backup: the backup opens as a draft of its own.
fn restore_unsaved(
    docs: &mut Docs,
    unsaved: &mut [Unsaved],
    covered: &[Option<DocId>],
    dir: &Path,
) -> (Vec<usize>, bool) {
    let mut restored = Vec::new();
    let mut changed = false;
    let describe = |u: &mut Unsaved, d: &crate::docs::Doc| {
        let now = (d.path.clone(), d.untitled, Some(d.draft));
        let was = (u.path.clone(), u.untitled, u.draft);
        (u.path, u.untitled, u.draft) = now.clone();
        was != now
    };
    for (i, u) in unsaved.iter_mut().enumerate() {
        let file = dir.join(&u.file);
        if let Some(k) = covered
            .get(i)
            .copied()
            .flatten()
            .and_then(|id| docs.index_of_id(id))
        {
            let d = &mut docs.tabs[k];
            if d.restore.is_some() && d.fallback.is_none() && file.is_file() {
                d.fallback = Some(file);
            }
            changed |= describe(u, &docs.tabs[k]);
            continue;
        }
        if !file.is_file() {
            continue;
        }
        // Read now (a backup no tab waits for): one that cannot be read now stays listed and on
        // disk for the next start (audit 1 round 5, #3).
        let read_now = |docs: &mut Docs, u: &Unsaved, number: u32| match std::fs::read(&file) {
            Ok(bytes) => Some(docs.restore_untitled(number, &String::from_utf8_lossy(&bytes))),
            Err(e) => {
                eprintln!("mdedit: a backup cannot be read now ({e}); kept");
                docs.unread_backups.push(u.clone());
                None
            }
        };
        let k = match u.path.as_ref().filter(|p| p.is_file()) {
            Some(path) => {
                let k = docs.add_pending(path);
                if docs.tabs[k].restore.is_none() {
                    docs.tabs[k].restore = Some(file.clone());
                    restored.push(k);
                    Some(k)
                } else {
                    // The tab already takes other unsaved text of this file (a copy that is not
                    // certainly this draft's): this backup comes back as a draft of its own.
                    read_now(docs, u, 0)
                }
            }
            // A document that had no file, or whose file is gone since.
            None => read_now(docs, u, u.untitled),
        };
        if let Some(k) = k {
            // A backup from before 1.1 takes the id its file gives it, the same at every start.
            if let Some(d) = u.draft.or_else(|| crate::recovery::legacy_draft(&file, u))
                && !docs.tabs.iter().any(|t| t.draft == d)
            {
                docs.tabs[k].draft = d;
            }
            changed |= describe(u, &docs.tabs[k]);
        }
    }
    (restored, changed)
}

/// Whether the session's tab `i` is left out at start: the setting is on and the tab was looked
/// at for less than its seconds in all. The tab that was showing, a pinned one and one with unsaved
/// text always come back, and so does one the session has no count for (from before the count).
fn barely_seen(session: &Session, i: usize) -> bool {
    let p = &session.prefs;
    let Some(path) = session.tabs.get(i) else {
        return false;
    };
    let same = |q: &Path| mdshared_app::paths::same_path(q, path);
    let file = |pin: &crate::session::Pin| matches!(pin, crate::session::Pin::File(q) if same(q));
    // The tab that was showing is kept unless the owner asked for that one to count too.
    let showing =
        !p.brief_last && (i == session.active || session.active_tab.as_ref().is_some_and(file));
    let keep = showing
        || session.pinned.iter().any(file)
        || (session.unsaved.iter()).any(|u| u.path.as_deref().is_some_and(same));
    let counted = session.focus.iter().find(|(q, _)| same(q)).map(|&(_, s)| s);
    mdshared_app::brief::left_out(p.skip_brief, p.brief_secs, counted, keep)
}

fn backup_dir_of(session: &Path) -> Option<PathBuf> {
    session.parent().map(|d| d.join("backup"))
}

impl App {
    /// The rectangles of the active text's lines `lines` in the text area, as a frame that
    /// draws only the caret's lines draws them.
    fn band_rects(&mut self, lines: &[usize]) -> Vec<Rect> {
        let Some(i) = self.docs.active() else {
            return Vec::new();
        };
        let rect = self.areas.text;
        let doc = &self.docs.tabs[i];
        let area = view::text_area(doc, rect);
        let m = self.view.metrics(self.scale);
        let top = doc.ready().map_or(0.0, |r| r.view.top);
        lines
            .iter()
            .map(|&line| {
                let row = doc.ready().map_or(line, |r| r.row_of_line(line));
                let y0 = (area.y * self.scale).round()
                    + metrics::line_y(row, top, m.line_h).round() as f32;
                Rect::new(
                    area.x,
                    y0 / self.scale,
                    area.w,
                    m.line_h as f32 / self.scale,
                )
            })
            .collect()
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

#[cfg(windows)]
fn hwnd(w: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// The dark title bar and the corner rounding (Windows 11 draws it; Windows 10 stays square).
#[cfg(windows)]
fn style(w: &Window, dark: bool, corners: mdshared_ui::corners::Corners) {
    if let Some(h) = hwnd(w) {
        platform::style_window(h, dark);
        mdshared_ui::corners::set_window_corners(h, corners);
    }
}

#[cfg(windows)]
fn frame_report(w: &Window) -> String {
    hwnd(w).map(platform::frame_report).unwrap_or_default()
}

impl App {
    /// The window's events, without the loop they came from: `window_event` itself needs a live
    /// event loop, and a test drives the events here.
    pub(super) fn on_window_event(&mut self, event: WindowEvent) {
        self.window_event_here(event);
        self.popup_keeps_its_doc();
    }

    fn window_event_here(&mut self, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.request(After::Exit);
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                self.wants_frame = false;
                if !std::mem::take(&mut self.requested) {
                    self.expose = true;
                }
                self.draw();
            }
            WindowEvent::Moved(position) => {
                if let Some(w) = &self.window
                    && !w.is_maximized()
                    && w.is_minimized() != Some(true)
                    && w.fullscreen().is_none()
                {
                    self.session.set_window_position(position.x, position.y);
                    if self.save && self.session_path.is_some() {
                        self.size_save_due = Some(Instant::now() + SIZE_SAVE_DELAY);
                    }
                }
            }
            WindowEvent::Resized(size) => {
                if let Some(w) = &self.window {
                    self.maximized = w.is_maximized();
                }
                self.update_shadow(None);
                // The window reports the surface; the app lives in the content inside the margin
                // (the margin in force was just re-read by `update_shadow`).
                let was = self.size;
                self.size = self.content_size(size.width, size.height);
                // A menu hangs from what was under it: a bar button, a tab, a status field, the
                // caret, which a new size moves. It closes, as a system menu does (F9, D-325).
                if self.size != was {
                    self.close_popup();
                    if let Some(c) = self.parts_review.as_mut().filter(|c| c.shown) {
                        c.let_go();
                    }
                    // The rows moved under a note pressed in the notes pane: it is let go of.
                    self.library_drag_cancel();
                }
                if self.motion.theme_fade.is_some() {
                    self.resize_theme_fade(
                        size.width == 0
                            || size.height == 0
                            || self
                                .window
                                .as_ref()
                                .is_some_and(|w| w.is_minimized() == Some(true)),
                    );
                }
                self.size_save_due = Some(Instant::now() + SIZE_SAVE_DELAY);
                self.redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(c) = self.parts_review.as_mut() {
                    c.let_go();
                }
                self.scale = scale_factor as f32;
                self.update_shadow(None);
                if let Some(w) = &self.window {
                    let s = w.inner_size();
                    self.size = self.content_size(s.width, s.height);
                }
                self.resize_theme_fade(false);
                self.full = true;
                self.redraw();
            }
            WindowEvent::ThemeChanged(t) => {
                self.system_dark = t == WinTheme::Dark;
                self.full = true;
                self.redraw();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.update_shadow(Some(focused));
                if focused {
                    self.workflow_refresh_files();
                    self.motion.refresh();
                    self.focus_gained();
                } else {
                    self.ui.caret_on = true;
                    self.ui.hide_tip();
                    self.docs.seal();
                    self.end_held();
                    // An open menu closes, as a system menu does when its window loses the
                    // focus: none is left frosted when high contrast came on meanwhile (F10,
                    // D-325).
                    self.close_popup();
                }
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = Mods::from_winit(m.state()),
            WindowEvent::CursorMoved {
                position: PhysicalPosition { x, y },
                ..
            } => {
                // Surface coordinates to content coordinates (the margin is 0 without the
                // client-drawn shadow): negative or past the content in the outer resize band.
                let (x, y) = match &self.shadow {
                    Some(s) => s.to_content(x, y),
                    None => (x, y),
                };
                self.pointer_moved(x as f32 / self.scale, y as f32 / self.scale);
            }
            WindowEvent::CursorLeft { .. } => {
                if self.ui.drag.is_none() {
                    self.ui.hover = None;
                    // Leaving forgets what the tip was pointed at: coming back to the same spot
                    // arms it again with its whole delay, as before the tooltip had a state.
                    self.ui.tip.press(None);
                    self.ui.hide_tip();
                    self.redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.disk_busy() {
                    return;
                }
                // A viewer closed by hand is found out at the next click if the focus did not.
                if state == ElementState::Pressed {
                    if self.picture_dismiss_press(button) {
                        return;
                    }
                    self.preview_cancel_picture();
                    self.docs.links.check_on_input(Instant::now());
                }
                // A press on the page leaves the lead where it is: a selection there does not
                // move it.
                if state == ElementState::Pressed
                    && self.preview.is_some()
                    && !self.on_page(self.ui.mouse.0, self.ui.mouse.1)
                {
                    self.editor_leads();
                }
                match (state, button) {
                    // On a Mac, Control and a click is a right click (`Mods::control` is never
                    // set elsewhere).
                    (ElementState::Pressed, MouseButton::Left) if self.mods.control => {
                        self.control_click = true;
                        self.right_press();
                    }
                    (ElementState::Released, MouseButton::Left)
                        if std::mem::take(&mut self.control_click) => {}
                    (ElementState::Pressed, MouseButton::Left) => self.left_press(),
                    (ElementState::Released, MouseButton::Left) => self.left_release(),
                    (ElementState::Pressed, MouseButton::Right) => self.right_press(),
                    (ElementState::Pressed, MouseButton::Middle) => self.middle_press(),
                    (ElementState::Pressed, button) if self.parts_review_open() => {
                        self.parts_press(button)
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // The wheel over the page makes the page lead again (`preview_wheel`).
                if !self.picture_open() {
                    self.editor_leads();
                    self.wheel(delta);
                }
            }
            // A trackpad: a pinch zooms in steps; the smart-zoom tap (two fingers, twice) is the
            // actual size. winit reports both on macOS only.
            WindowEvent::PinchGesture { delta, phase, .. } => {
                if self.picture_open() {
                    return;
                }
                self.preview_cancel_picture();
                let steps = self.pinch.add(delta);
                for _ in 0..steps.unsigned_abs() {
                    self.command(if steps > 0 { C::ZoomIn } else { C::ZoomOut });
                }
                if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    self.pinch.end();
                }
            }
            WindowEvent::DoubleTapGesture { .. } => {
                if !self.picture_open() {
                    self.preview_cancel_picture();
                    self.command(C::ZoomReset);
                }
            }

            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                if matches!(event.logical_key, Key::Named(NamedKey::Alt)) {
                    return;
                }
                self.editor_leads();
                // A key's press asks, once in a while; its release and its auto-repeat do not.
                self.ask_on_key(event.state, event.repeat);
                self.key(&event);
            }
            // Text an input method made: an accent typed with a dead key or chosen by holding a
            // key, or Chinese, Japanese or Korean input. Input methods are on only on macOS.
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => self.ime_commit(&text),
            // The input method's candidate window goes under the caret.
            // What it is composing shows where it will go, and its candidate window goes under
            // the caret.
            WindowEvent::Ime(winit::event::Ime::Preedit(text, cursor)) => {
                self.ime_preedit(text, cursor)
            }
            WindowEvent::Ime(winit::event::Ime::Enabled) => self.ime_area(),
            WindowEvent::Ime(winit::event::Ime::Disabled) => self.ime_preedit(String::new(), None),
            WindowEvent::DroppedFile(path) => self.dropped(path),
            _ => {}
        }
    }

    /// A key asks after the viewer: its press, not its release, and not its auto-repeat while
    /// the key is held. `check_on_input` keeps the asks two seconds apart.
    fn ask_on_key(&mut self, state: ElementState, repeat: bool) {
        if state == ElementState::Pressed && !repeat {
            self.docs.links.check_on_input(Instant::now());
        }
    }
}

#[cfg(all(test, windows))]
thread_local! {
    static TEST_STARTUP_FOCUS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (w, h, max) = self.session.window_size().unwrap_or((1280, 800, false));
        let title = strings::window_title(self.docs.active_doc().map(|d| d.title()).as_deref());
        let mut attributes = Window::default_attributes()
            .with_title(title)
            .with_decorations(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(w.max(520) as f64, h.max(360) as f64))
            .with_maximized(max || self.args.maximize);
        // A test run: shown without the focus and kept under every other window.
        if self.args.behind {
            attributes = attributes
                .with_active(false)
                .with_window_level(WindowLevel::AlwaysOnBottom);
        }
        // The window class and icon: off Linux this returns the attributes unchanged.
        attributes = mdshared_ui::window::identify(
            attributes,
            "mdedit",
            Some(include_bytes!("../../../assets/mdedit.png")),
        );
        // Back on the saved monitor if it is still there. Older settings only have a point
        // and still use the title-row reachability check.
        if let Some(state) = self
            .session
            .window_state
            .as_deref()
            .and_then(mdshared_ui::window_state::WindowState::from_setting)
        {
            let monitors: Vec<_> = event_loop
                .available_monitors()
                .map(window_restore::monitor)
                .collect();
            if let Some(place) = window_restore::restore(&state, &monitors) {
                attributes =
                    attributes.with_position(PhysicalPosition::new(place.rect.x, place.rect.y));
            }
        } else if let Some((x, y)) = self.session.window_position() {
            let reachable = event_loop.available_monitors().any(|monitor| {
                let (origin, size) = (monitor.position(), monitor.size());
                let (px, py) = (i64::from(x) + 60, i64::from(y) + 16);
                let (mx, my) = (i64::from(origin.x), i64::from(origin.y));
                px >= mx
                    && px < mx + i64::from(size.width)
                    && py >= my
                    && py < my + i64::from(size.height)
            });
            if reachable {
                attributes = attributes.with_position(PhysicalPosition::new(x, y));
            }
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes = attributes.with_undecorated_shadow(true);
        }
        // Transparent, and `with_inner_size` (the content size) grown by the margin, only where
        // the client-drawn shadow will be used (not on KDE, not on Windows): the attributes come
        // back unchanged there.
        // Rounded corners need the margin on KDE too (KWin's route is opaque).
        let corners = self.session.corners;
        let attributes = mdshared_ui::shadow::Shadow::prepare_corners(
            attributes,
            mdshared_ui::shadow::Mode::from_env(),
            corners,
            event_loop,
        );
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("mdedit: no window: {e}");
                event_loop.exit();
                return;
            }
        };
        mdshared_ui::window::created(&window);
        // macOS: the menu bar, with Quit as the Exit command, which asks about unsaved changes
        // (winit's ends the process at once).
        let wake = self.docs.waker();
        mdshared_ui::menu_bar::install("mdedit", move |c| wake(Wake::Menu(c)));
        self.trace.stage("window created");
        self.scale = window.scale_factor() as f32;
        self.maximized = window.is_maximized();
        self.shadow = mdshared_ui::shadow::Shadow::attach_corners(
            &window,
            mdshared_ui::shadow::Mode::from_env(),
            corners,
        );
        // The minimum is a content size whatever the route.
        let min = LogicalSize::new(520.0, 360.0);
        match &self.shadow {
            Some(s) => s.set_min_content_size(&window, min),
            None => window.set_min_inner_size(Some(min)),
        }
        let size = window.inner_size();
        self.size = self.content_size(size.width, size.height);
        #[cfg(windows)]
        style(&window, self.dark(), corners);
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|context| softbuffer::Surface::new(&context, window.clone()));
        match surface {
            Ok(mut s) => {
                // The client-drawn margin is transparent: Wayland buffers must carry alpha (the
                // content bitmap's alpha is always 255). A no-op elsewhere.
                if self.shadow.as_ref().is_some_and(|s| s.wants_alpha()) {
                    s.set_premultiplied_alpha(true);
                }
                self.surface = Some(s);
                // The frost may already be on (a first frame with the setting set).
                #[cfg(not(windows))]
                self.sync_surface_alpha();
            }
            Err(e) => {
                eprintln!("mdedit: no surface: {e}");
                event_loop.exit();
                return;
            }
        }
        let input = (
            window.has_focus(),
            platform::caret_blink_time as fn() -> Option<Duration>,
        );
        #[cfg(all(test, windows))]
        let input = TEST_STARTUP_FOCUS.with(|focus| {
            focus.take().map_or(input, |focused| {
                (focused, || Some(Duration::from_millis(500)))
            })
        });
        self.start_window_input(input.0, Instant::now(), input.1);
        self.window = Some(window);
        self.trace.stage("surface");
        // The hidden first frame waits a little for the text and its colours.
        let dark = self.dark();
        let applied = self
            .docs
            .wait_load(self.started + LOAD_WAIT, self.service.as_ref(), dark);
        if applied.active_ready {
            self.trace_load();
        }
        self.drain();
        self.wait_first_colours(self.started + COLOUR_WAIT);
        self.draw();
        // `--place`, for the launch that opened this window.
        if let Some(rect) = self.args.place {
            self.place(rect);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        self.woken(wake);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.on_window_event(event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Focused time: the tab in front while the window has the focus.
        let showing = self
            .docs
            .active_doc()
            .map(|d| d.id)
            .filter(|_| self.focused);
        self.docs.focus_tick(showing, Instant::now());
        self.library_tick(Instant::now());
        // A folder read for the library that waited for another card to close (audit 4, C8).
        self.import_take();
        // A drop's paths are all in once the pass is done: one read for them, and its result
        // taken here as well (D-250).
        self.task_flush_drops();
        self.task_add_take();
        if self.drain() {
            self.redraw();
        }
        if self.exit {
            // The viewer goes back to the files it was showing the text of, and to where its
            // window was.
            self.docs.links.finish();
            // The size is saved once: the loop comes here again before it ends, and a second
            // pass would save the window as it is now, not as it was before a side-by-side
            // preview.
            let first = !std::mem::replace(&mut self.size_saved, true);
            if first && !self.leave_side_by_side() {
                self.save_size();
            }
            self.finish_session(first);
            self.trace.cpu("exit");
            event_loop.exit();
            if first {
                // The loop reads an exit asked for here only after the next event, and a close
                // that comes from the system alone (the taskbar's "Close window") is followed
                // by none: the window stayed open until the pointer moved. This is that event.
                (self.docs.waker())(Wake::Instance);
            }
            return;
        }
        if self.docs.watch_changed {
            self.docs.watch_changed = false;
            if let Some(w) = self.watcher.as_mut() {
                let paths = self.docs.paths();
                w.set_files(paths.iter().map(PathBuf::as_path));
            }
        }
        self.persist_if_changed();
        self.recover_due = self.recovery.poll(&self.docs, Instant::now());
        self.link_due = self.docs.link_poll(Instant::now());
        // However a link ended in this pass, an open menu no longer checks it.
        self.follow_links();
        if self.preview.is_some() && self.preview_sync() {
            self.trace_preview_page();
            self.redraw();
        }
        self.results_due = self.results_sync(Instant::now());
        // The last preview is over (stopped, its tab closed, the viewer gone): the windows go
        // back to where they were.
        if self.tiling.is_some() && self.docs.links.is_empty() {
            self.end_side_by_side();
        }
        if !self.settled && !self.first && self.is_settled() {
            self.settled = true;
            // Off the path to the first frame: whether mdview is there to offer previews.
            self.look_for_viewer();
            self.look_for_crash();
            // The system's wish for less motion, read and watched before the first menu opens
            // (Linux's portal answers on a helper thread); nothing when motion is off.
            self.watch_motion();
            self.trace.stage("loading and colouring idle");
            self.trace.memory("idle");
            self.trace.cpu("idle");
            if self.args.preview_pane && self.preview.is_none() {
                self.toggle_preview_pane();
            }
            self.parts_run_demo();
        }
        if self.type_steps.is_some() && self.settled && self.preview_ready() {
            self.type_step();
            if self.exit {
                return;
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }
        if self.steps.is_some() && self.settled {
            self.step();
            if self.exit {
                return;
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }
        let next = self.next_wake(Instant::now());
        if self.exit {
            return;
        }
        if self.wants_frame {
            self.wants_frame = false;
            if let Some(w) = &self.window {
                self.requested = true;
                w.request_redraw();
            }
        }
        event_loop.set_control_flow(match next {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
}

/// How far above the page's bottom a toast at rest stands (the toolkit's own 28 px).
const TOAST_BOTTOM: f32 = 28.0;

impl App {
    fn banner_flags(&self) -> [bool; 4] {
        [
            self.docs.updates.bar().is_some(),
            self.docs.crash.is_some(),
            !self.docs.stale.is_empty(),
            self.docs.rename_bar().is_some(),
        ]
    }

    /// The colour wait and position requests may lay out before any paint. Reserve full
    /// height then, just as the first paint will. Later, use the last painted heights
    /// for animations in progress, without starting or advancing them from layout.
    fn layout_banner_t(&self) -> [f32; 4] {
        let shown = self.banner_flags();
        let snap = !self.motion.banners_composed
            || !self.docs.prefs.animations
            || !self.motion.anim.animates();
        std::array::from_fn(|i| {
            match (
                shown[i],
                snap || (i == 3 && shown[i] && self.motion.rename_returns(self.docs.rename_offer)),
            ) {
                (false, _) => 0.0,
                (true, true) => 1.0,
                (true, false) => self.motion.banner_t[i],
            }
        })
    }

    /// The height below the command bar: formatting, replace, and the notice strips.
    fn notice_h(&self, banner_t: [f32; 4]) -> f32 {
        let strip = if self.ui.replace_open {
            crate::ui::REPLACE_H
        } else {
            0.0
        };
        let format = if self.format.is_some() {
            crate::format_bar::FORMAT_H
        } else {
            0.0
        };
        let ai = if self.ai.bar.is_some() {
            view::ai_bar_h(self.logical().0)
        } else {
            0.0
        };
        format
            + strip
            + banner_t
                .into_iter()
                .map(crate::motion::banner_height)
                .sum::<f32>()
            + ai
    }

    /// Works out where everything goes now (the split's roles and share, the minimap, the
    /// panels) and makes it the current layout; a change repaints everything.
    pub(super) fn relayout_areas(&mut self) {
        self.relayout_areas_for(self.layout_banner_t());
    }

    fn relayout_areas_for(&mut self, banner_t: [f32; 4]) {
        let (w, h) = self.logical();
        let areas = Areas::compute(
            w,
            h,
            self.ui.panes.files,
            self.ui.panes.files_w,
            self.notice_h(banner_t),
        )
        .with_results(self.ui.results.open, self.ui.results.height);
        // A split whose second tab was closed, or became the active one, is over.
        if self.docs.other.is_some() && self.docs.pane1().is_none() {
            self.docs.other = None;
        }
        let visual = self.visual_on();
        let areas = areas
            .with_split(
                self.docs.other.is_some() && !visual,
                self.docs.other_left,
                self.docs.split_ratio,
            )
            .with_preview(self.preview.is_some() && !visual, self.docs.split_ratio)
            .with_minimap(self.docs.minimap && self.docs.active().is_some() && !visual);
        let areas = self.with_visual(areas);
        if areas != self.areas {
            self.areas = areas;
            self.full = true;
        }
    }

    /// A switch to Markdown the AI made, undone since: taken back (with its rename bar).
    fn drop_undone_switches(&mut self) {
        let dark = self.dark();
        if self.docs.drop_undone_switches(self.service.as_ref(), dark) {
            self.full = true;
        }
    }

    /// The layout pass of a frame without drawing: areas, scroll clamping, colour requests.
    fn compose_layout_only(&mut self) {
        self.drop_undone_switches();
        self.format = crate::format_bar::shown(&self.docs);
        self.sync_side_by_side();
        self.sync_theme(false);
        self.compare_sync();
        self.docs.sync_wrap();
        let (w, h) = self.logical();
        self.areas = Areas::compute(
            w,
            h,
            self.ui.panes.files,
            self.ui.panes.files_w,
            self.notice_h(self.layout_banner_t()),
        )
        .with_results(self.ui.results.open, self.ui.results.height)
        .with_preview(
            self.preview.is_some() && !self.visual_on(),
            self.docs.split_ratio,
        )
        .with_minimap(self.docs.minimap && self.docs.active().is_some() && !self.visual_on());
        self.areas = self.with_visual(self.areas);
        let text = self.areas.text;
        let mut geom = None;
        if let Some(doc) = self.docs.active_doc_mut() {
            geom = self.view.layout(doc, text, self.scale);
        }
        if let Some(rect) = self.areas.other {
            let inner = crate::ui::split_inner(
                rect,
                self.docs.other_left,
                1.0 / self.scale,
                self.areas.minimap_other.is_some(),
            );
            let (view, scale) = (&mut self.view, self.scale);
            self.docs.with_pane(1, |doc| view.layout(doc, inner, scale));
        }
        self.request_colours();
        self.request_colours_other();
        self.map_plan = [self.minimap_plan(0, geom), None];
        self.request_colours_map(0);
        self.request_colours_map(1);
    }

    /// Applies `--goto`, `--select`, `--find`, `--scroll` and `--hscroll` once the active
    /// document is ready and laid out.
    fn apply_positions(&mut self) {
        let a = self.args.clone();
        let line_h = self.view.metrics(self.scale).line_h;
        let scale = self.scale;
        if a.split_same && self.docs.show_in_other_pane() {
            self.docs.other_left = a.split_left;
            self.docs.split_ratio = a.split_ratio.unwrap_or(0.5);
        }
        if let Some(r) = self.docs.active_ready_mut() {
            let at = |r: &crate::docs::Ready, lc: crate::args::LineCol| {
                let pos = mdedit_core::Position {
                    line: lc.line - 1,
                    col: lc.col - 1,
                };
                r.buffer.snap_to_grapheme(r.buffer.offset(pos))
            };
            for &n in &a.bookmarks {
                let line = n.clamp(1, r.buffer.len_lines().max(1)) - 1;
                if let Err(k) = r.bookmarks.binary_search(&line) {
                    r.bookmarks.insert(k, line);
                }
            }
            for &n in &a.folds {
                let line = n.clamp(1, r.buffer.len_lines().max(1)) - 1;
                if let Some(end) =
                    mdedit_core::fold::block_end(&r.buffer, line, crate::live::tab_width())
                {
                    r.view.folds.fold(line, end);
                }
            }
            if let Some(lc) = a.goto {
                let o = at(r, lc);
                r.view.sel = mdedit_core::Selection::at(o);
                view::reveal(r, o, true);
            }
            if let Some((from, to)) = a.select {
                let (f, t) = (at(r, from), at(r, to));
                r.view.sel = mdedit_core::Selection {
                    anchor: f,
                    caret: t,
                    goal_col: None,
                };
                view::reveal(r, t, false);
            }
            if let Some((from, to)) = a.select_column {
                r.select_column(
                    (from.line.saturating_sub(1), from.col.saturating_sub(1)),
                    (to.line.saturating_sub(1), to.col.saturating_sub(1)),
                );
                view::reveal(r, r.view.sel.caret, false);
            }
        }
        if a.replace.is_some() {
            // The strip opens over the selection, as the Replace command would have it.
            self.docs.capture_replace_scope(false);
        }
        if let Some(text) = &a.type_text {
            self.docs.edit(EditOp::Insert(text), self.service.as_ref());
        }
        if let Some(keys) = &a.type_keys {
            for c in keys.chars() {
                let mut buf = [0; 4];
                let op = if c == '\n' {
                    EditOp::Newline
                } else {
                    EditOp::Insert(c.encode_utf8(&mut buf))
                };
                self.docs.edit(op, self.service.as_ref());
            }
        }
        if let Some(q) = &a.find {
            self.ui.find.set_text(q);
            self.ui.match_case = a.match_case;
            self.ui.whole_word = a.whole_word;
            self.ui.regex = a.regex;
            self.docs.find_set(q, self.ui.options());
            if a.find_in_tabs {
                self.find_in_tabs();
            }
        }
        if a.notes {
            self.ui.panes.files = true;
            self.ui.set_pane_face(crate::ui::PaneFace::Notes);
        }
        if a.outline {
            self.library_read_abandon();
            self.ui.set_pane_face(crate::ui::PaneFace::Functions);
            self.ui.outline.fill_now(&self.docs);
        }
        if let Some(with) = &a.replace {
            self.ui.replace.set_text(with);
            self.ui.replace_open = true;
        }
        if let Some(r) = self.docs.active_ready_mut() {
            if let Some(px) = a.scroll {
                view::scroll_rows(r, (px * scale) as f64 / line_h as f64);
            }
            if let Some(px) = a.hscroll {
                r.view.left = px as f64;
            }
        }
        self.apply_other_positions();
        self.compose_layout_only();
    }

    /// `--other-goto`, `--other-select`, `--other-fold` and `--other-scroll`: the second pane's
    /// view of the document, placed as the first's flags place the first.
    fn apply_other_positions(&mut self) {
        let a = self.args.clone();
        let (line_h, scale) = (self.view.metrics(self.scale).line_h, self.scale);
        self.docs.with_pane(1, |doc| {
            let Some(r) = doc.ready_mut() else { return };
            let at = |r: &crate::docs::Ready, lc: crate::args::LineCol| {
                let pos = mdedit_core::Position {
                    line: lc.line - 1,
                    col: lc.col - 1,
                };
                r.buffer.snap_to_grapheme(r.buffer.offset(pos))
            };
            for &n in &a.other_folds {
                let line = n.clamp(1, r.buffer.len_lines().max(1)) - 1;
                if let Some(end) =
                    mdedit_core::fold::block_end(&r.buffer, line, crate::live::tab_width())
                {
                    r.view.folds.fold(line, end);
                }
            }
            if let Some(lc) = a.other_goto {
                let o = at(r, lc);
                r.view.sel = mdedit_core::Selection::at(o);
                view::reveal(r, o, true);
            }
            if let Some((from, to)) = a.other_select {
                let (f, t) = (at(r, from), at(r, to));
                r.view.sel = mdedit_core::Selection {
                    anchor: f,
                    caret: t,
                    goal_col: None,
                };
                view::reveal(r, t, false);
            }
            if let Some(px) = a.other_scroll {
                view::scroll_rows(r, (px * scale) as f64 / line_h as f64);
            }
        });
    }
}

/// Renders one state to a PNG without a window (`--shot`).
fn shot(mut app: App, path: &Path) -> i32 {
    // `--motion-clock MS`: what the shot sets moving — an open menu's hover rows, the command
    // palette, Settings, a notice bar — moves on a clock of its own from the first frame that shows it,
    // and is stepped by `MS` before the picture is taken (a still window would draw it done).
    if app.args.motion_clock.is_some() && app.args.theme_flip.is_none() {
        app.motion.shot_fade();
    }
    let (lw, lh) = app.args.size.unwrap_or((1280, 800));
    app.scale = app.args.scale.unwrap_or_else(platform::system_scale);
    app.size = (
        (lw as f32 * app.scale).round() as u32,
        (lh as f32 * app.scale).round() as u32,
    );
    if let Some(dark) = app.args.theme_flip
        && app.args.dark.is_none()
    {
        // The form is built with Theme set to System in both palettes.
        app.docs.theme = ThemeChoice::System;
        app.system_dark = !dark;
    }
    let dark = app.dark();
    app.sync_theme(false);
    if app.args.split {
        app.docs.toggle_split();
        if app.docs.other.is_some() {
            app.docs.other_left = app.args.split_left;
            app.docs.split_ratio = app.args.split_ratio.unwrap_or(0.5);
        }
    }
    for i in 0..app.docs.tabs.len() {
        app.docs.load_now(i, app.service.as_ref(), dark);
    }
    app.compose_layout_only();
    app.apply_positions();
    // The mark of a preview, with nothing started or sent. With an mdview mode chosen for the
    // Preview button, drawn as with mdview found (the same on every machine) and side by side
    // when that is the mode, so that the shot shows the button lit.
    if app.args.demo_link && app.docs.prefs.preview_mode != mdedit_core::prefs::PreviewMode::Window
    {
        app.docs.viewer = true;
    }
    if app.args.demo_link
        && let Some((id, path, name)) = app
            .docs
            .active_doc()
            .map(|d| (d.id, d.path.clone(), d.name()))
    {
        let now = Instant::now();
        match path {
            Some(path) => app.docs.links.link(id, path.into(), None, None, now),
            None => (app.docs.links).link_untitled(id, name, crate::link::Opening::default(), now),
        }
        app.docs.links.side_by_side =
            chrome::preview_mode(&app.docs) == mdedit_core::prefs::PreviewMode::SideBySide;
    }
    app.shot_compare();
    // Wait for the colours of the visible lines.
    let deadline = Instant::now() + SHOT_COLOUR_WAIT;
    loop {
        app.drain();
        app.compose_layout_only();
        if app.is_settled() || Instant::now() >= deadline {
            break;
        }
        if let Some(s) = &app.service {
            let colored = s.wait(deadline.min(Instant::now() + Duration::from_millis(50)));
            app.docs.colored(colored);
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // A static shot can show a report from last time on its first paint. A native
    // launch checks for it only after that paint, when the window settles.
    app.look_for_crash();
    if app.args.preview_pane {
        app.look_for_viewer();
        app.toggle_preview_pane();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.preview_ready() && Instant::now() < deadline {
            app.compose_layout_only();
            app.preview_sync();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if app.args.preview_switch {
        let active = app.docs.active();
        let next = app.docs.tabs.iter().enumerate().find_map(|(i, doc)| {
            (Some(i) != active && previewable(doc) && doc.ready().is_some()).then_some(i)
        });
        match next {
            Some(i) if app.preview_ready() => app.docs.activate(i),
            _ => {
                eprintln!("mdedit: --preview-switch needs a drawn page and another Markdown tab");
                return 1;
            }
        }
    }
    if let Some((x, y)) = app.args.preview_click {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.compose();
            if app
                .page_area()
                .zip(app.preview.as_ref())
                .is_none_or(|(area, pane)| pane.can_press(area))
                || Instant::now() >= deadline
            {
                break;
            }
            app.preview_sync();
            std::thread::sleep(Duration::from_millis(5));
        }
        app.ui.mouse = (x, y);
        if app.preview_press(x, y, 1) {
            app.left_release();
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.preview.as_ref().is_some_and(|p| p.picture_pending())
                && Instant::now() < deadline
            {
                app.compose_layout_only();
                app.preview_sync();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if !app.picture_open() {
            eprintln!("mdedit: --preview-click {x},{y} did not open a picture");
            return 1;
        }
    }
    app.compose();
    if app.args.pane_focus {
        app.focus_pane(app.ui.pane_face());
    }
    // Unlike a launch notice, this demo is meant to enter after the first paint.
    if app.args.motion_clock.is_some()
        && let Some(stage) = &app.args.update_bar
    {
        app.docs.updates.preview(stage);
    }
    if let Some(t) = app.args.macro_prompt.clone() {
        app.ui.naming = true;
        app.ui.focus_field(crate::ui::BarField::Goto);
        app.ui.goto.set_text(&t);
    }
    let text = app.areas.text;
    // `--menu-fade-ms`: the menu part way into its entrance, on a clock moved by hand.
    let fade = app.args.menu_fade_ms.filter(|_| app.args.menu.is_some());
    if fade.is_some() {
        app.motion.shot_fade();
    }
    match app.args.menu {
        Some(ShotMenu::Main) => app.open_popup(PopupKind::Main),
        Some(ShotMenu::MainEnd) => {
            app.open_popup(PopupKind::Main);
            if let Some(p) = app.ui.popup.as_mut() {
                p.root_mut().scroll_to_end();
            }
        }
        Some(ShotMenu::Recent) => app.open_popup(PopupKind::Recent),
        Some(ShotMenu::Preview) => {
            // The picture is the same on every machine: as it is with mdview found.
            app.docs.viewer = true;
            app.compose();
            app.open_popup(PopupKind::Preview);
        }
        Some(ShotMenu::BarAi) => app.open_popup(PopupKind::Ai),
        Some(ShotMenu::BarAiPrompts) => {
            use mdedit_core::ai::{PROMPTS_TEMPLATE, parse_prompts};
            app.docs.ai_prompts = parse_prompts(PROMPTS_TEMPLATE);
            app.open_popup_cached(PopupKind::Ai);
            if app.args.hover.is_none() {
                app.compose();
                let row = app.ui.popup.as_ref().and_then(|p| {
                    let menu = p.root();
                    menu.items
                        .iter()
                        .position(|item| item.id == Act::AiPrompt(2) && item.enabled)
                        .map(|i| menu.row_rect(i))
                });
                let Some(row) = row else {
                    eprintln!("mdedit: the AI menu shot did not show the saved prompt");
                    return 1;
                };
                app.args.hover = Some((row.x + 24.0, row.cy()));
            }
        }
        Some(ShotMenu::MainView) => {
            app.open_popup(PopupKind::Main);
            app.compose();
            if let Some(p) = app.ui.popup.as_mut() {
                p.root_mut().hover = p.root().items.iter().position(|i| i.id == Act::ViewMenu);
            }
            app.open_sub(PopupKind::Main, PopupKind::View, true);
        }
        Some(ShotMenu::MainMacro) => {
            app.open_popup(PopupKind::Main);
            app.compose();
            if let Some(p) = app.ui.popup.as_mut() {
                p.root_mut().hover = p.root().items.iter().position(|i| i.id == Act::MacroMenu);
            }
            app.open_sub(PopupKind::Main, PopupKind::Macro, true);
        }
        Some(ShotMenu::View) => app.open_popup(PopupKind::View),
        Some(ShotMenu::Macro) => app.open_popup(PopupKind::Macro),
        Some(ShotMenu::MacroRec) => {
            app.macros.recording = Some(Vec::new());
            app.open_popup(PopupKind::Macro);
        }
        Some(ShotMenu::Minimap) => {
            if let Some(r) = app.hit_rect(Hit::Minimap) {
                app.ui.mouse = (r.x + r.w * 0.5, r.y + 120.0);
                app.right_press();
            }
        }
        Some(ShotMenu::Complete) => app.open_completion(true),
        Some(ShotMenu::CompleteSnippet) => {
            app.open_completion(true);
            app.completion_accept_first();
        }
        Some(ShotMenu::Eol) => app.open_popup(PopupKind::Eol),
        Some(ShotMenu::Encoding) => app.open_popup(PopupKind::Encoding),
        Some(ShotMenu::Tab) => {
            if let Some(r) = app.hit_rect(Hit::Tab(0)) {
                app.ui.mouse = (r.x + 30.0, r.cy());
                app.right_press();
            }
        }
        Some(ShotMenu::TextKey) => app.key_pressed(crate::keys::Key::Menu, None),
        Some(ShotMenu::Text) => {
            app.ui.mouse = (
                text.x + text.w * app.args.menu_at.unwrap_or(0.3),
                text.y + 160.0,
            );
            app.right_press();
        }
        Some(
            m @ (ShotMenu::TextLines
            | ShotMenu::TextConvert
            | ShotMenu::TextMarkdown
            | ShotMenu::TextAi),
        ) => {
            app.ui.mouse = (
                text.x + text.w * app.args.menu_at.unwrap_or(0.3),
                text.y + 160.0,
            );
            app.right_press();
            app.compose();
            let sub = match m {
                ShotMenu::TextLines => PopupKind::Lines,
                ShotMenu::TextConvert => PopupKind::Convert,
                ShotMenu::TextAi => PopupKind::Ai,
                _ => PopupKind::Markdown,
            };
            if let Some(p) = app.ui.popup.as_mut() {
                p.root_mut().hover = p
                    .root()
                    .items
                    .iter()
                    .position(|i| i.id.submenu() == Some(sub));
            }
            app.open_sub(PopupKind::Text, sub, true);
        }
        Some(ShotMenu::Language) => {
            app.compose();
            app.activate(Hit::StatusLanguage);
        }
        Some(ShotMenu::MainLibrary) => {
            app.open_popup(PopupKind::Main);
            app.compose();
            if let Some(p) = app.ui.popup.as_mut() {
                p.root_mut().hover = p.root().items.iter().position(|i| i.id == Act::LibraryMenu);
            }
            app.open_sub(PopupKind::Main, PopupKind::Library, true);
        }
        Some(ShotMenu::Library) => app.command(crate::commands::CommandId::Library),
        Some(ShotMenu::LibraryAdd) => app.command(crate::commands::CommandId::LibraryAdd),
        Some(ShotMenu::LibraryPane) => {
            app.command(crate::commands::CommandId::ToggleLibraryPane);
        }
        Some(ShotMenu::LibraryCursor) => {
            app.command(crate::commands::CommandId::ToggleLibraryPane);
            app.compose();
            app.library_focus();
            for _ in 0..4 {
                app.ui.library.step(true);
            }
            app.compose();
        }
        Some(
            m @ (ShotMenu::LibraryRow
            | ShotMenu::LibrarySection
            | ShotMenu::LibraryEmpty
            | ShotMenu::LibraryRename
            | ShotMenu::LibraryNewGroup
            | ShotMenu::LibraryRemove),
        ) => {
            use crate::library_pane::Kind;
            use crate::ui::LibAct;
            app.command(crate::commands::CommandId::ToggleLibraryPane);
            app.compose();
            let first = |app: &App, note: bool| {
                app.ui.library.rows.iter().position(|r| {
                    if note {
                        matches!(r.kind, Kind::Note { .. })
                    } else {
                        r.kind == Kind::Section
                    }
                })
            };
            match m {
                ShotMenu::LibraryEmpty => {
                    if let Some(r) = app.areas.files {
                        app.ui.mouse = (r.cx(), r.bottom() - 40.0);
                        app.right_press();
                    }
                }
                ShotMenu::LibraryRename => {
                    if let Some(i) = first(&app, true) {
                        app.act(Act::Library(LibAct::Rename, i));
                        app.ui.library.field.set_text("Receipts 2026");
                    }
                }
                ShotMenu::LibraryNewGroup => {
                    app.act(Act::Library(LibAct::NewGroup, 0));
                    app.ui.library.field.set_text("Work: 2026");
                }
                ShotMenu::LibraryRemove => {
                    if let Some(i) = first(&app, false) {
                        app.act(Act::Library(LibAct::Remove, i));
                    }
                }
                _ => {
                    let note = m == ShotMenu::LibraryRow;
                    if let Some(r) =
                        first(&app, note).and_then(|i| app.hit_rect(Hit::LibraryRow(i)))
                    {
                        app.ui.mouse = (r.x + 80.0, r.cy());
                        app.right_press();
                    }
                }
            }
        }
        Some(ShotMenu::RenameBar) => {
            if let Some(doc) = app.docs.active_doc().map(|d| d.id) {
                app.ai_made_markdown(doc, None);
            }
        }
        Some(ShotMenu::CrashBar) => {
            // Only presence is read while drawing; this demo never opens a report.
            app.docs.crash = Some("crash-demo.txt".into());
        }
        Some(ShotMenu::StaleBar) => {
            if let Some(id) = app.docs.active_doc().map(|d| d.id) {
                app.docs.stale = vec![id];
            }
        }
        Some(ShotMenu::Find) => {
            if let Some(r) = app.hit_rect(Hit::Find) {
                app.ui.mouse = (r.x + 60.0, r.cy());
                app.right_press();
            }
        }
        None => {}
    }
    match app.args.dialog {
        Some(ShotDialog::About) => app.open_dialog(DialogKind::About),
        Some(ShotDialog::Shortcuts) => app.open_dialog(DialogKind::Shortcuts),
        Some(ShotDialog::Recent) => app.open_dialog(DialogKind::Recent),
        Some(ShotDialog::Macros) => app.open_dialog(DialogKind::Macros),
        Some(ShotDialog::Settings) => app.open_settings(),
        Some(ShotDialog::Unsaved) => {
            if let Some(id) = app.docs.active_doc().map(|d| d.id) {
                app.ask(DialogKind::Unsaved, id, After::Nothing);
            }
        }
        Some(
            ShotDialog::Runs
            | ShotDialog::RunsParts
            | ShotDialog::RunUndoParts
            | ShotDialog::RunUndoPartsKept
            | ShotDialog::RunUndoManyPermanent
            | ShotDialog::RunUndo
            | ShotDialog::RunUndoGroup
            | ShotDialog::RunUndoRecycled
            | ShotDialog::RunsNewer
            | ShotDialog::RunsStanding
            | ShotDialog::RunUndoOriginal
            | ShotDialog::RunUndoLater
            | ShotDialog::RunUndoneLater
            | ShotDialog::RunUndoMoved
            | ShotDialog::RunUndoneMoved
            | ShotDialog::RunUndoPictures
            | ShotDialog::RunUndonePictures,
        ) => {
            let which = app.args.dialog;
            app.runs_demo(which);
        }
        Some(ShotDialog::LibraryDelete | ShotDialog::LibraryDeleteLong) => {
            app.open_dialog(DialogKind::LibraryDelete);
            if let Some(d) = app.ui.dialog.as_mut() {
                d.subject = if app.args.dialog == Some(ShotDialog::LibraryDeleteLong) {
                    strings::library_delete_body(
                        "Japan 2025, Tokyo, Kyoto and the long way home",
                        "japan-2025-tokyo-kyoto-and-the-long-way-home.md",
                        23,
                    )
                } else {
                    strings::library_delete_body("Japan 2025", "japan-2025.md", 23)
                };
            }
        }
        Some(ShotDialog::LibraryRemoveLong) => {
            app.open_dialog(DialogKind::LibraryRemove);
            if let Some(d) = app.ui.dialog.as_mut() {
                d.subject = strings::library_remove_body(
                    "Japan 2025: Tokyo, Kyoto, Osaka, Nara and the long way home, every stop",
                    23,
                );
            }
        }
        None => {}
    }
    if let Some(q) = app.args.palette.clone() {
        app.open_palette(&q);
        app.settle_palette();
    }
    app.shot_replace();
    if let Some(kind) = app.args.ai_demo.clone() {
        app.ai_demo(&kind);
    }
    // After the AI demonstration, which opens Settings on AI service and fills what the engine
    // would have said: a section named shows its page.
    if let Some(name) = app.args.settings_section.clone() {
        app.show_settings_section(&name);
    }
    if let Some(name) = app.args.settings_focus.clone() {
        app.focus_settings_row(&name);
    }
    // A Settings switch turned, and the frame caught part way into its slide, on a clock moved
    // by hand: the Typing page's pair switch (the Animations one would turn motion off).
    if let Some(ms) = app.args.settings_ms
        && app.ui.settings.is_some()
    {
        // Paint the open dialog at rest before setting just the switch in motion.
        app.compose();
        app.motion.shot_fade();
        if let Some(f) = app.ui.settings.as_mut() {
            f.focus_row(crate::app::modal::AUTO_PAIR);
        }
        // Register the old knob position, then start the transition at t = 0.
        app.compose();
        app.key_pressed(crate::keys::Key::Name(crate::keys::KeyName::Space), None);
        app.compose();
        for step in crate::motion::shot_steps(ms) {
            app.motion.advance_ms(step);
            app.compose();
        }
    }
    // The Files tree with its first folder opened, the chevron part way through its turn.
    if let Some(ms) = app.args.tree_ms {
        app.motion.shot_fade();
        if let Some(i) = app
            .ui
            .tree
            .rows()
            .iter()
            .position(|r| r.is_dir && !r.expanded)
        {
            app.ui.tree.toggle(i);
        }
        for step in crate::motion::shot_steps(ms) {
            app.motion.advance_ms(step);
            app.compose();
        }
    }
    if let Some(kind) = app.args.plan_demo.clone() {
        app.plan_demo(&kind);
    }
    if let Some(kind) = app.args.move_demo.clone() {
        app.move_demo(&kind);
    }
    if let Some(kind) = app.args.task_demo.clone()
        && !app.parts_demo(&kind)
    {
        if kind == "parts-undo-recovery-new" {
            eprintln!("mdedit: the Undo recovery shot did not produce its dialog");
            return 1;
        }
        app.task_demo(&kind);
    }
    if let Some(kind) = app.args.note_demo.clone() {
        app.note_demo(&kind);
    }
    if let Some(kind) = app.args.library_demo.clone()
        && !app.library_demo(&kind)
    {
        app.library_order_demo(&kind);
    }
    // Settings was opened before the demonstrations: its library row as they leave it (D-311).
    app.settings_sync_held();
    // A plan a demonstration opened, ticked and left: the Notes pane's "Plan ready" row (5.3).
    if app.args.plan_parked && app.plan_is_open() {
        use crate::keys::{Key, KeyName};
        app.command(crate::commands::CommandId::ToggleLibraryPane);
        app.key_pressed(Key::Name(KeyName::Space), None);
        app.key_pressed(Key::Name(KeyName::Escape), None);
        // The pane opened after the first frame: every region is painted again for the shot.
        app.sigs = [0; 10];
    }
    // `--field-menu`: the edit menu of the box that has the keys (the palette's, or a name
    // being typed on the plan screen), opened by Shift+F10 as a person would, on the box as
    // last drawn.
    if app.args.field_menu {
        use crate::keys::{Key, KeyName};
        app.compose();
        app.mods.shift = true;
        app.key_pressed(Key::Name(KeyName::F(10)), None);
        app.mods.shift = false;
    }
    if app.ui.dialog.is_some()
        || app.ui.popup.is_some()
        || app.palette_open()
        || app.plan_is_open()
        || app.task_is_open()
        || app.parts_review_open()
    {
        app.compose();
    }
    if let Some(ms) = fade {
        for step in crate::motion::shot_steps(ms) {
            app.motion.advance_ms(step);
            app.compose();
        }
    }
    if let Some((x, y)) = app.args.hover {
        // Show the row's own fade, not another picture of the menu entering.
        if app.args.motion_clock.is_some() && app.ui.popup.is_some() {
            for step in crate::motion::shot_steps(117) {
                app.motion.advance_ms(step);
                app.compose();
            }
        }
        // A shot of a hover fade moves on a clock of its own from the first frame that sets
        // it: a still window would draw the hovered look at rest on that frame, and the steps
        // after it would show a finished fade.
        if app.args.hover_ms.is_some() {
            app.motion.shot_fade();
        }
        app.pointer_moved(x, y);
        // What the pointer is over can change what is drawn and hit (the fold chevrons).
        app.compose();
        app.pointer_moved(x, y);
        // A shot shows the tip at once (no pointer waits for its rest), and `--tip-ms` steps
        // the animator into its fade. The tip counts on the real clock (`pointer_moved` chose
        // its due by it), so it is shown by that one, not by the animator's moved clock. A
        // shot of what the hover sets moving in the title row takes no tip: none is stray.
        if app.args.hover_ms.is_some() || app.args.motion_clock.is_some() {
            app.ui.hide_tip();
        } else {
            let due = Instant::now() + mdshared_ui::anim::document::TIP_DELAY;
            app.ui.tip.tick(due);
        }
        if let Some(ms) = app.args.tip_ms {
            app.motion.shot_fade();
            for step in crate::motion::shot_steps(ms) {
                app.motion.advance_ms(step);
                app.compose();
            }
        }
        if let Some(p) = app.ui.popup.as_mut() {
            p.root_mut().pointer(x, y);
        }
        // `--hover-ms`: what the title row's hover set moving, that far in, on the shot's clock.
        if let Some(ms) = app.args.hover_ms {
            for step in crate::motion::shot_steps(ms) {
                app.motion.advance_ms(step);
                app.compose();
            }
        }
    }
    // `--motion-clock MS`: the menu rows, the palette and the bars, that far into their motion.
    if let Some(ms) = app
        .args
        .motion_clock
        .filter(|_| app.args.theme_flip.is_none())
    {
        app.compose();
        for step in crate::motion::shot_steps(ms) {
            app.motion.advance_ms(step);
            app.compose();
        }
    }
    // The caret in its visible phase, and no toast: a shot is the same on every run.
    app.ui.caret_on = true;
    if app.args.demo_recovered.is_none() {
        app.docs.clear_toast();
    }
    shot_toasts(&mut app);
    if let Some(dark) = app.args.theme_flip {
        // Establish the old palette (and an already-open Settings dialog) before flipping.
        app.compose();
        app.motion.shot_fade();
        if app.args.dark.is_none() {
            app.on_window_event(WindowEvent::ThemeChanged(if dark {
                WinTheme::Dark
            } else {
                WinTheme::Light
            }));
        } else {
            app.set_theme(if dark {
                ThemeChoice::Dark
            } else {
                ThemeChoice::Light
            });
        }
        app.compose();
        for step in crate::motion::shot_steps(app.args.motion_clock.unwrap_or(85)) {
            app.motion.advance_ms(step);
            app.compose();
        }
    }
    app.full = true;
    app.compose();
    // `--frame`: the window as the client-drawn margin puts it on screen.
    let framed = app
        .args
        .frame
        .map(|c| frame_of(&app.screen, c, app.scale as f64, app.dark()));
    let written = match framed.as_ref().unwrap_or(&app.screen).write_png(path) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("mdedit: could not write {}: {e}", path.display());
            1
        }
    };
    // The library demonstration's folder is this shot's own: gone with it (review of #53, F21).
    library_order_demo::remove_made();
    if library_order_demo::DEMO_FAILED.load(std::sync::atomic::Ordering::Relaxed) {
        return 1;
    }
    written
}

/// `--toast`: confirmations as toasts, the earlier ones at rest and stacked, the last one coming
/// in under them; with `--motion-ms` it is that far into its entrance, on a clock moved by hand,
/// at rest without it. A toast pushed onto another waits for its lift before it enters, so a
/// toast shot runs the animator on its own clock even at rest: what it draws is at rest, and
/// still the same on every run.
fn shot_toasts(app: &mut App) {
    let Some((last, earlier)) = app.args.toasts.split_last() else {
        return;
    };
    let (last, earlier) = (last.clone(), earlier.to_vec());
    app.motion.shot_fade();
    app.compose();
    let say = |docs: &mut crate::docs::Docs, text: &str| {
        if let Some(failure) = text.strip_prefix('!') {
            docs.fail_toast(failure);
        } else if let Some(status) = text.strip_prefix('~') {
            docs.set_toast(status);
        } else {
            docs.confirm_toast(text);
        }
    };
    for text in &earlier {
        say(&mut app.docs, text);
        app.compose();
        shot_settle(app);
    }
    say(&mut app.docs, &last);
    app.compose();
    match app.args.motion_ms {
        Some(ms) => {
            for step in crate::motion::shot_steps(ms) {
                app.motion.advance_ms(step);
                app.compose();
            }
        }
        None => shot_settle(app),
    }
}

/// Steps a shot's clock 16 ms at a time until nothing moves (a second's worth at most).
fn shot_settle(app: &mut App) {
    for _ in 0..63 {
        if app.motion.due.is_none() {
            break;
        }
        app.motion.advance_ms(16);
        app.compose();
    }
}

/// What `--frame` renders: `content` with the shadow margin and `corners`, composited over a flat
/// backdrop (a mid grey, lighter for a dark window so its shadow shows), by the same code the
/// client-drawn window uses (`shadow::Frame`). The picture is larger than the content by the margin.
fn frame_of(content: &Bitmap, corners: Corners, scale: f64, dark: bool) -> Bitmap {
    let frame = mdshared_ui::shadow::Frame::with_radius(scale, true, corners.px(scale));
    let backdrop = if dark {
        [0x5a, 0x5a, 0x5f]
    } else {
        [0xc8, 0xc8, 0xcd]
    };
    let (width, height, pixels) =
        frame.preview(&content.pixels, content.width, content.height, backdrop);
    Bitmap {
        width,
        height,
        pixels,
    }
}

/// Starts the editor; the process exit code.
pub fn run() -> i32 {
    let started = Instant::now();
    let args = Args::parse(std::env::args().skip(1));
    let trace = Trace::new(args.trace, started);
    trace.stage("arguments parsed");
    if args.check_update {
        return crate::updater::check_and_print();
    }
    if args.install_update {
        return mdshared_app::updater::install_and_restart_guarded(
            &crate::updater::APP,
            &crate::updater::fetch,
        );
    }
    // From an AppImage this writes the desktop entry and icon (on a thread); elsewhere nothing.
    mdshared_ui::desktop_entry::ensure(mdshared_ui::desktop_entry::Spec {
        name: "mdedit",
        display_name: "mdedit",
        comment: "Text editor",
        icon_png: include_bytes!("../../../assets/mdedit.png"),
        mime_types: mdshared_ui::desktop_entry::EDITOR_MIME_TYPES,
        categories: &["Utility", "TextEditor", "Development"],
    });
    let explicit = std::env::var_os("MDEDIT_SETTINGS").map(PathBuf::from);
    // A `--no-session` window reads no settings at all -- so it has no library, no snippets and
    // no saved prompts -- unless `MDEDIT_SETTINGS` names a settings file for this build. That
    // file is read for settings and its library is used; the session itself is still not read or
    // written (CLAUDE.md rule 9).
    let settings_override = if args.no_session {
        explicit.clone()
    } else {
        None
    };
    // A shot never touches the user's session; it may read a scratch one named by MDEDIT_SETTINGS.
    let mut session_path = match (args.no_session, args.shot.is_some()) {
        (true, _) => None,
        (false, true) => explicit,
        (false, false) => {
            explicit.or_else(|| mdshared_app::settings::default_settings_path("mdedit"))
        }
    };
    // Where the pasted pictures' folder goes: beside the settings file this run reads. A run with
    // no session and no `MDEDIT_SETTINGS` has none and keeps its pictures in a folder of its own
    // in the temporary folder, never in the owner's data folder.
    crate::notes_task::set_pasted_root(if args.no_session {
        settings_override.as_deref()
    } else {
        session_path.as_deref()
    });
    // The settings path this window listens on for other launches, kept even when the session
    // itself is not used (`session_path` set to `None` below).
    let instance_path = session_path.clone().filter(|_| args.shot.is_none());
    // Held while the window runs: this launch has the settings folder (mdshared_app::folder_lock).
    let mut _folder_lock = None;
    // Why this window runs without its session, to say once it is open.
    let mut no_session_note: Option<String> = None;
    if let Some(settings) = session_path.clone().filter(|_| args.shot.is_none()) {
        let settings = &settings;
        // Started by a restart: the window that started it is still closing; wait it out, or the
        // hand-over below would go to it and leave no window.
        mdshared_app::relaunch::wait_for_predecessor(std::env::args().skip(1), settings);
        // A window is already open: hand it the files and quit, before any window work. A launch
        // that asks for a line, a place or a follow hands each file over with that.
        let mut requests = args.requests();
        // `--folder` goes over as one more path: the running window opens it as its folder.
        let mut paths = args.files.clone();
        if let Some(dir) = &args.folder {
            paths.push(dir.clone());
            if !requests.is_empty() {
                requests.push(Request::new(dir));
            }
        }
        let forward = || {
            if requests.is_empty() {
                mdshared_app::single::forward("mdedit", settings, &paths)
            } else {
                requests
                    .iter()
                    .all(|r| mdshared_app::single::forward_request("mdedit", settings, r))
            }
        };
        // A window that is still starting is waited for, not run beside.
        match mdshared_app::folder_lock::claim(settings, forward, mdshared_app::folder_lock::WAIT) {
            mdshared_app::folder_lock::Claim::Own(lock) => _folder_lock = lock,
            mdshared_app::folder_lock::Claim::Handed => return 0,
            mdshared_app::folder_lock::Claim::Busy => {
                session_path = None;
                no_session_note = Some(crate::commands::strings::SESSION_BUSY.to_string());
            }
        }
    }
    // A live update is for a window that shows the file already: with none, there is nothing to do.
    if args.follow && args.shot.is_none() {
        return 0;
    }
    // A session file that is there but cannot be read (another program has it open a moment, a
    // disk error) is tried again for a while; failing that, this window runs without it, so it
    // neither writes over it nor drops the drafts it lists (audit 2).
    let session = match session_path.as_deref().map(Session::read_patiently) {
        None => Session::default(),
        Some(Ok(s)) => s,
        Some(Err(e)) => {
            session_path = None;
            no_session_note = Some(crate::commands::strings::session_unreadable(&e));
            Session::default()
        }
    };
    trace.stage("session read");

    // The proxy exists only once the event loop does; until then wakes are dropped and the
    // loop drains the channels when it starts.
    let proxy: Arc<Mutex<Option<EventLoopProxy<Wake>>>> = Arc::new(Mutex::new(None));
    let cell = proxy.clone();
    let waker: Waker = Arc::new(move |w| {
        if let Ok(p) = cell.lock()
            && let Some(p) = p.as_ref()
        {
            let _ = p.send_event(w);
        }
    });
    let mut docs = Docs::new(platform::code_page(), waker.clone());
    // The preferences: the file's, with any `--pref` of this run over them.
    let mut session = session;
    if !args.prefs.is_empty() {
        let text = format!("{}\n{}", session.prefs.serialize(), args.prefs.join("\n"));
        session.prefs = mdedit_core::prefs::Prefs::parse(&text);
    }
    docs.prefs = session.prefs.clone();
    crate::live::apply(&session.prefs);
    docs.recents = session.recent.clone();
    docs.check_updates = session.check_updates;
    if let Some(stage) = &args.update_bar
        && !(args.shot.is_some() && args.motion_clock.is_some())
    {
        docs.updates.preview(stage);
    }
    docs.zoom = args.zoom.unwrap_or(session.zoom);
    docs.whitespace = args.whitespace || session.whitespace;
    // The preferences' minimap and wrap are the defaults of a new window and document: the view
    // commands change them for this run only.
    docs.wrap = args.wrap || session.wrap || session.prefs.word_wrap;
    docs.minimap = args.minimap || session.minimap || session.prefs.minimap;
    docs.format_bar = session.format_bar;
    docs.theme = match args.dark {
        Some(true) => ThemeChoice::Dark,
        Some(false) => ThemeChoice::Light,
        None => session.theme,
    };
    // A folder among the files is the Files pane's folder, as `--folder` is (and as the same
    // argument is when it is handed to a running window); `--folder` wins.
    let dir_arg = args.files.iter().find(|f| f.is_dir());
    docs.folder = args
        .folder
        .as_deref()
        .or(dir_arg.map(PathBuf::as_path))
        .map(canonical_or_absolute)
        .or_else(|| session.folder.clone());
    docs.marks = crate::marks::Marks::from_session(&session.marks);
    docs.places = crate::places::Places::from_session(&session.places);
    let mut active = None;
    let restore = session.prefs.restore_session;
    for (i, path) in session.tabs.iter().enumerate().filter(|_| restore) {
        if path.is_file() && !barely_seen(&session, i) {
            let k = docs.add_pending(path);
            if i == session.active {
                active = Some(k);
            }
        }
    }
    // Text a run that did not end normally left behind: one listing of its folder.
    let mut recovery = crate::recovery::Recovery::new(
        session_path
            .as_deref()
            .filter(|_| args.shot.is_none())
            .and_then(crate::recovery::dir_of),
    );
    let backups = session_path.as_deref().and_then(backup_dir_of);
    let (restored, recovered, remapped) = bring_back(
        &mut docs,
        &mut recovery,
        &mut session.unsaved,
        backups.as_deref(),
    );
    docs.start_day(&mut session);
    docs.start_focus(&session);
    // The pinned tabs are marked now and put first once every index taken here is used.
    if restore {
        docs.mark_pinned(&session.pinned);
        active = docs.start_tab(&session, active);
    }
    if active.is_none() && !docs.tabs.is_empty() {
        active = Some(0);
    }
    for (i, f) in args.files.iter().filter(|f| !f.is_dir()).enumerate() {
        let k = docs.add_pending(f);
        if i == 0 {
            active = Some(k);
        }
    }
    // `--new`: a document that has no file, in front.
    if args.new_document {
        active = Some(docs.new_untitled());
    }
    // `--compare A B`: both files are tabs, the first active; the comparison starts once they
    // are read.
    let mut compare_ids = None;
    if let Some((x, y)) = &args.compare {
        let (a, b) = (docs.add_pending(x), docs.add_pending(y));
        active = Some(a);
        if a != b {
            compare_ids = Some((docs.tabs[a].id, docs.tabs[b].id));
            docs.other = Some(docs.tabs[b].id);
            docs.other_left = false;
        }
    }
    let w = waker.clone();
    let service = HighlightService::spawn(move || w(Wake::Highlight));
    let mut app = App::new(args, docs, trace, session_path, session, settings_override);
    app.compare_wait = compare_ids;
    app.recovery = recovery;
    let recovered_count = app.args.demo_recovered.unwrap_or(recovered);
    if recovered_count > 0 {
        app.docs
            .set_toast(&crate::commands::strings::recovered(recovered_count));
    }
    if let Some(note) = &no_session_note {
        app.docs.set_toast(note);
    }
    // Macros are read from here when first wanted, not now.
    app.macros.path = app
        .session_path
        .as_deref()
        .filter(|_| app.save)
        .and_then(|p| p.parent())
        .map(|d| d.join("macros.txt"));
    if app.args.demo_macros {
        app.macros.demo();
    }
    // The find options and the boxes' earlier entries come back with the session.
    let (case, word, regex) = app.session.find_options;
    app.ui.match_case = app.args.match_case || case;
    app.ui.whole_word = app.args.whole_word || word;
    app.ui.regex = app.args.regex || regex;
    app.ui.find_recall = crate::recall::Recall::from_items(app.session.find_history.clone());
    app.ui.replace_recall = crate::recall::Recall::from_items(app.session.replace_history.clone());
    app.service = Some(service);
    app.view.zoom = app.docs.zoom;
    app.sync_theme(false);
    // Read at once, so their tabs show as modified without being visited.
    for k in restored {
        if matches!(app.docs.tabs[k].state, DocState::Pending) {
            app.docs.start_load(k);
        }
    }
    if let Some(i) = active {
        app.docs.activate(i);
        trace.stage("load started");
    }
    let pins = app.session.pinned.clone();
    app.docs.pinned_first(&pins);
    if app.docs.prefs.offer_stale {
        app.docs.offer_stale_tabs();
    }
    // The split view comes back when both its files did (and the second is not the active one).
    if let Some(split) = app.session.split.clone() {
        app.docs
            .restore_split(&split.path, split.left, split.ratio());
    }
    let a = app.args.clone();
    restore_pane(&mut app.ui, &app.session, &a);
    app.ui.results.folder.set_text(&app.session.find_folder);
    app.ui.results.kinds.set_text(&app.session.find_kinds);
    if let Some(h) = app.session.results_h {
        app.ui.results.height = (h as f32).max(crate::results::RESULTS_MIN_H);
    }
    app.ui.tree.set_root(app.docs.folder.clone());

    if let Some(path) = a.shot.clone() {
        app.focused = true;
        return shot(app, &path);
    }
    let positions = a.goto.is_some()
        || a.type_text.is_some()
        || a.type_keys.is_some()
        || a.select.is_some()
        || a.select_column.is_some()
        || a.find.is_some()
        || a.scroll.is_some()
        || a.hscroll.is_some();
    if positions {
        app.positions_for = app.docs.active_doc().map(|d| d.id);
    }
    app.saved_sig = app.session_sig();
    // A backup that now names another document is written down before any recovery copy can be
    // written under that name (audit 1 round 3, #5).
    if remapped && !app.save_session() {
        // Not written: the next pass of the loop tries again.
        app.saved_sig = 0;
    }
    let event_loop = match EventLoop::<Wake>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mdedit: no event loop: {e}");
            return 1;
        }
    };
    let p = event_loop.create_proxy();
    if let Ok(mut slot) = proxy.lock() {
        *slot = Some(p.clone());
    }
    // macOS hands a running bundle its files as an event, also the files it was launched with.
    let po = p.clone();
    mdshared_ui::open_documents::on_open(move |paths| {
        let _ = po.send_event(Wake::Open(paths));
    });
    trace.stage("event loop");
    if let Some(settings) = &instance_path {
        let p = p.clone();
        app.incoming =
            mdshared_app::single::listen_requests_waking("mdedit", settings, move || {
                let _ = p.send_event(Wake::Instance);
            });
    }
    let pw = p.clone();
    app.watcher = FileWatcher::new(move || {
        let _ = pw.send_event(Wake::Files);
    });
    app.updates_at_launch();
    let _ = event_loop.run_app(&mut app);
    // A restart starts the new version last, with the window gone and the session written. The
    // new process waits for this one to end before it looks for a running instance.
    let restart = app.restart.take();
    drop(app);
    if let Some(target) = restart
        && let Err(e) = mdshared_app::relaunch::spawn(&target)
    {
        eprintln!("mdedit: could not start {}: {e}", target.display());
    }
    0
}

/// A content size in device px as the logical size the session keeps (and `with_inner_size`
/// takes back, before `Shadow::prepare` adds the margin).
/// The left pane at start: shut or open, which face it showed, and how wide. The face comes
/// back unless the command line asked for the pane (`--files`, or a folder to open). Only the
/// flags are set: the library is read when the pane's first frame is due, not here.
fn restore_pane(ui: &mut Ui, session: &Session, a: &Args) {
    let forced = a.folder.is_none() && a.files.iter().any(|f| f.is_dir());
    ui.panes.files = a.files_pane.or(session.files).unwrap_or(false) || forced;
    if ui.panes.files
        && a.files_pane.is_none()
        && !forced
        && let Some(face) = session.pane
    {
        ui.set_pane_face(face);
    }
    if let Some(w) = session.files_w {
        ui.panes.files_w = (w as f32).clamp(PANE_MIN, PANE_MAX);
    }
    // `--notes`: the notes pane at start, on any launch, not only one with a position to go to
    // (review of #53, F19): the first frame measured with a library is one with its rows.
    if a.notes {
        ui.panes.files = true;
        ui.set_pane_face(crate::ui::PaneFace::Notes);
    }
}

fn logical_size((w, h): (u32, u32), scale: f64) -> (u32, u32) {
    let size = winit::dpi::PhysicalSize::new(w, h).to_logical::<f64>(scale);
    (size.width.round() as u32, size.height.round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Key;
    use crate::session::TabState;
    use mdshared_ui::keys::KeyName;

    fn app() -> App {
        let args = Args::parse(["--no-session".to_string()]);
        let mut docs = Docs::new(1254, Arc::new(|_| {}));
        docs.new_untitled();
        let trace = Trace {
            on: false,
            started: Instant::now(),
        };
        App::new(args, docs, trace, None, Session::default(), None)
    }

    /// D-316: the first frame takes the worker's first answer, which leaves lines over the
    /// language's limit plain, instead of waiting for their colours; the full answer colours
    /// them a moment later.
    #[test]
    fn the_first_frame_does_not_wait_for_long_lines_and_colours_them_after() {
        let dir = super::files_tests::scratch("first-colours");
        let mut text = String::from("# Notes with **long** lines");
        for n in 0..40 {
            let mut p = format!("Paragraph {n}: **bold**, `code` and ");
            while p.len() < 3000 {
                p.push_str("[a link](https://example.com/page) with *emphasis*, ");
            }
            text.push('\n');
            text.push_str(&p);
        }
        let path = dir.join("note.md");
        std::fs::write(&path, &text).unwrap();
        let mut app = super::files_tests::app();
        // Give the first short line the test's time budget, then hold the worker
        // after that answer so the full reply cannot be queued until we release it.
        let (release, gate) = std::sync::mpsc::channel::<()>();
        app.service = Some(HighlightService::spawn_for_test(move || {
            let _ = gate.recv();
        }));
        let dark = app.dark();
        let i = app.docs.open(&path);
        app.docs.load_now(i, app.service.as_ref(), dark);
        let deadline = Instant::now() + Duration::from_secs(20);
        app.wait_first_colours(deadline);
        assert!(
            Instant::now() < deadline,
            "the partial answer ends the wait"
        );
        let spans = |r: &crate::docs::Ready, line: usize| {
            r.view.colors.line(line, dark).map_or(0, <[_]>::len)
        };
        let r = app.docs.active_ready().expect("loaded");
        let shown = view::shown_lines(r);
        assert!(shown.end > 6, "{shown:?}");
        assert!(
            r.view.colors.covers(&shown, dark),
            "the first frame has colours"
        );
        assert!(r.view.colors.partial, "it did not wait for the long lines");
        assert!(
            spans(r, 0) > 0,
            "the heading is coloured in the first frame"
        );
        assert_eq!(
            spans(r, 1),
            0,
            "a long paragraph is plain in the first frame"
        );
        assert!(!app.is_settled(), "the full colours are still to come");
        // The next answer colours the paragraphs.
        drop(release);
        let deadline = Instant::now() + Duration::from_secs(60);
        while app
            .docs
            .active_ready()
            .is_some_and(|r| r.view.colors.partial)
        {
            assert!(Instant::now() < deadline, "the full colours never came");
            let got = app.service.as_ref().unwrap().wait(deadline);
            app.docs.colored(got);
        }
        let r = app.docs.active_ready().unwrap();
        assert!(spans(r, 1) > 10, "the long paragraph is coloured after");
        assert!(spans(r, 0) > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The update bar offers Restart in the installed state only, and only with a file to start.
    #[test]
    fn the_bar_shows_restart_only_when_installed_with_a_file_to_start() {
        let mut app = app();
        app.size = (900, 600);
        for (stage, restart) in [
            ("available", false),
            ("installing", false),
            ("installed-plain", false),
            ("installed", true),
        ] {
            app.docs.updates.preview(stage);
            app.compose();
            assert_eq!(
                app.hit_rect(Hit::UpdateRestart).is_some(),
                restart,
                "{stage}"
            );
            assert_eq!(
                app.hit_rect(Hit::UpdateGo).is_some(),
                stage == "available",
                "{stage}"
            );
        }
    }

    /// Restart is Exit that then starts the new version: with nothing unsaved it closes at once.
    #[test]
    fn restart_closes_like_exit_and_remembers_what_to_start() {
        let mut app = app();
        app.docs.updates.preview("installed");
        app.activate(Hit::UpdateRestart);
        assert!(app.exit);
        assert_eq!(app.restart, Some(PathBuf::from("/preview/app")));
        // Exit itself starts nothing.
        let mut plain = self::app();
        plain.docs.updates.preview("installed");
        plain.request(After::Exit);
        assert!(plain.exit);
        assert_eq!(plain.restart, None);
    }

    /// With unsaved changes and no session to keep them in, Restart asks what Exit asks, and
    /// cancelling it aborts the restart: nothing closes and nothing is remembered to start.
    #[test]
    fn restart_asks_about_unsaved_changes_and_a_cancel_aborts_it() {
        let mut app = app();
        app.docs.updates.preview("installed");
        assert!(app.docs.edit(EditOp::Insert("x"), None));
        app.activate(Hit::UpdateRestart);
        assert!(!app.exit, "asked first");
        assert_eq!(
            app.ui.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::Unsaved)
        );
        assert_eq!(app.ui.pending.map(|p| p.after), Some(After::Restart));
        // Cancel (the third button).
        app.answer(2);
        assert!(!app.exit && app.restart.is_none());
        assert!(app.ui.pending.is_none());
        // Discard goes on to the restart.
        app.activate(Hit::UpdateRestart);
        app.answer(1);
        assert!(app.exit);
        assert_eq!(app.restart, Some(PathBuf::from("/preview/app")));
    }

    /// winit sends no release when the window loses the mouse capture mid-drag (Alt+Tab on
    /// Windows): losing the focus ends a selection being dragged in the text, so a plain move
    /// after coming back does not extend it.
    #[test]
    fn losing_the_focus_ends_a_selection_drag_in_the_text() {
        let mut app = app();
        app.size = (900, 600);
        assert!(app.docs.edit(
            EditOp::Insert("one two three\nfour five six\nseven eight nine\n"),
            None
        ));
        app.compose();
        let t = app.areas.text;
        let (x, y) = (t.x + 60.0, t.y + 8.0);
        app.ui.mouse = (x, y);
        app.left_press();
        assert!(matches!(app.ui.drag, Some(Drag::Select { .. })));
        app.drag_to(app.ui.drag.unwrap(), x + 40.0, y);
        let held = app.docs.active_ready().unwrap().view.sel.range();
        assert!(!held.is_empty(), "the drag selected something");
        app.end_held();
        assert!(app.ui.drag.is_none());
        app.pointer_moved(x + 40.0, y + 40.0);
        assert_eq!(app.docs.active_ready().unwrap().view.sel.range(), held);
        assert!(app.ui.autoscroll_due.is_none());
    }

    #[test]
    fn focus_loss_forgets_a_control_click_without_its_release() {
        let mut a = app();
        a.mods.control = true;
        a.on_window_event(WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        });
        assert!(a.control_click);
        a.on_window_event(WindowEvent::Focused(false));
        assert!(!a.control_click);
    }

    #[test]
    fn a_collapsed_text_area_has_no_pointer_offset() {
        let mut a = app();
        a.areas.text.w = 0.0;
        assert_eq!(a.text_offset(0.0, 0.0), None);
    }

    /// A press and release at `(x, y)`.
    fn click_at(app: &mut App, x: f32, y: f32) {
        app.ui.mouse = (x, y);
        app.left_press();
        app.left_release();
    }

    /// The find box, focused by a click, holding `text`, laid out at 900 by 600.
    fn find_box_with(text: &str) -> (App, Rect) {
        let mut app = app();
        app.size = (900, 600);
        app.compose();
        let r = app.hit_rect(Hit::Find).expect("the find box");
        click_at(&mut app, r.cx(), r.cy());
        app.field_pointer.cancel();
        app.ui.find.set_text(text);
        app.compose();
        (app, r)
    }

    /// Logical x of the caret stop before character `i` of the find box's text.
    fn find_stop(app: &mut App, i: usize) -> f32 {
        let area = app.field_area().expect("the find box");
        let text = app.ui.find.text().to_string();
        let mut p = Painter::new(&mut app.screen, &mut app.gfx, app.scale);
        area.x + p.caret_stops(mdshared_ui::gfx::Face::Ui, 13.0, &text)[i]
    }

    /// A double click in the find box takes a word and a triple click all of it; a press on the
    /// magnifier or in the box's border, beside the text, is taken at the nearest end of the
    /// text; Shift extends from the caret.
    #[test]
    fn the_find_box_takes_multi_clicks_shift_and_presses_beside_its_text() {
        let (mut app, r) = find_box_with("alpha beta");
        assert!(app.ui.find_focused && app.ui.field == BarField::Find);
        let in_beta = (find_stop(&mut app, 7) + find_stop(&mut app, 8)) / 2.0;
        click_at(&mut app, in_beta, r.cy());
        assert!(!app.ui.find.has_selection());
        click_at(&mut app, in_beta, r.cy());
        assert_eq!(app.ui.find.selected_text(), "beta");
        click_at(&mut app, in_beta, r.cy());
        assert_eq!(app.ui.find.selected_text(), "alpha beta");
        // The magnifier, left of the text: the caret goes to the start.
        app.field_pointer.cancel();
        click_at(&mut app, r.x + 12.0, r.cy());
        assert_eq!(app.ui.find.caret(), (0, 0));
        // Shift and a press in the border over "beta": from the start to there.
        app.field_pointer.cancel();
        app.mods.shift = true;
        let x = find_stop(&mut app, 6);
        click_at(&mut app, x, r.y + 0.5);
        app.mods.shift = false;
        assert_eq!(app.ui.find.selected_text(), "alpha ");
    }

    /// The find box's selection dragged past its right end goes on with the text, a step each
    /// time the timer comes while the pointer rests there, until the end of the text is
    /// selected; letting go stops the timer.
    #[test]
    fn a_selection_dragged_past_the_find_boxs_end_scrolls_on_at_rest() {
        let long = "word ".repeat(60);
        let long = long.trim_end();
        let (mut app, r) = find_box_with(long);
        app.key_pressed(Key::Name(KeyName::Home), None);
        app.compose();
        app.ui.mouse = (find_stop(&mut app, 0), r.cy());
        app.left_press();
        assert_eq!(app.ui.drag, Some(Drag::FindSelect));
        app.pointer_moved(r.right() + 30.0, r.cy());
        assert!(app.ui.find.selected_text().len() < long.len());
        // The loop is woken for it.
        let first = app
            .field_pointer
            .deadline()
            .expect("the scroll waits for its timer");
        let before = first - Duration::from_millis(1);
        assert!(app.timers(before).is_some_and(|t| t <= first));
        let mut now = before;
        let mut steps = 0;
        while let Some(due) = app.field_pointer.deadline() {
            now = now.max(due);
            app.timers(now);
            steps += 1;
            assert!(steps < 2000, "the scroll ends");
        }
        assert!(steps > 0, "the timer scrolled the text");
        assert_eq!(app.ui.find.selected_text(), long);
        app.left_release();
        assert!(app.ui.drag.is_none());
        assert!(app.field_pointer.deadline().is_none());
    }

    /// Audit 1, finding 1 and round 2: with "Restore tabs at start" off, drafts kept at exit
    /// come back at every start, and the session keeps naming their backups after the first
    /// pruning, also for a document whose file is gone and an untitled number already taken.
    #[test]
    fn kept_drafts_survive_restarts_with_restore_off() {
        let dir = std::env::temp_dir().join(format!("mdedit-kept-drafts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let backups = dir.join("backup");
        std::fs::create_dir_all(&backups).unwrap();
        let file = dir.join("gone.txt");
        std::fs::write(&file, "file text\n").unwrap();
        let fresh = || {
            let mut d = Docs::new(1254, Arc::new(|_| {}));
            d.prefs.restore_session = false;
            d
        };
        // The first run: an untitled draft, a draft of a file, and Exit keeps both.
        let mut docs = fresh();
        docs.new_untitled();
        assert!(docs.edit(EditOp::Insert("draft"), None));
        let i = docs.open(&file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("edited "), None));
        let mut unsaved = docs.write_backups(&backups).unwrap();
        assert_eq!(unsaved.len(), 2);
        // The file goes; the next start has another untitled tab holding number 1.
        std::fs::remove_file(&file).unwrap();
        for run in 0..3 {
            let mut docs = fresh();
            docs.new_untitled();
            restore_unsaved(&mut docs, &mut unsaved, &[], &backups);
            let texts: Vec<String> = docs
                .tabs
                .iter()
                .filter(|d| d.modified())
                .map(|d| d.ready().unwrap().buffer.rope().to_string())
                .collect();
            assert!(texts.contains(&"draft".to_string()), "run {run}: {texts:?}");
            assert!(
                texts.contains(&"edited file text\n".to_string()),
                "run {run}"
            );
            // The session's first pruning keeps both.
            let tabs: Vec<TabState> = docs.tabs.iter().map(|d| d.tab_state()).collect();
            let kept = Unsaved::prune(&unsaved, &tabs);
            assert_eq!(kept.len(), 2, "run {run}: {kept:?}");
            unsaved = docs.write_backups(&backups).unwrap();
            assert_eq!(unsaved.len(), 2, "kept again by exit {run}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 3, #1 and #5: a draft of a file that is gone and an untitled draft with a
    /// newer recovery copy both came back, and a second interruption before any new copy was
    /// written. Both texts come back at every start, and an exit keeps both; the session entries
    /// name the tabs they stand for, so Save As on one drops only its own entry.
    #[test]
    fn two_drafts_survive_a_second_interruption() {
        use crate::recovery::Recovery;
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("mdedit-two-drafts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let backups = dir.join("backup");
        std::fs::create_dir_all(&backups).unwrap();
        let file = dir.join("gone.txt");
        std::fs::write(&file, "file text\n").unwrap();
        let fresh = || {
            let mut d = Docs::new(1254, Arc::new(|_| {}));
            d.prefs.restore_session = false;
            d
        };
        let texts = |docs: &Docs| {
            let mut t: Vec<String> = docs
                .tabs
                .iter()
                .filter(|d| d.modified())
                .map(|d| d.ready().unwrap().buffer.rope().to_string())
                .collect();
            t.sort();
            t
        };
        // The first run: a draft of a file and an untitled draft, kept by Exit.
        let mut docs = fresh();
        let i = docs.open(&file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("edited "), None));
        let u = docs.new_untitled();
        docs.activate(u);
        assert!(docs.edit(EditOp::Insert("draft"), None));
        let mut unsaved = docs.write_backups(&backups).unwrap();
        assert_eq!(unsaved.len(), 2);
        // The second run types on in the untitled draft; its copy is written, then it dies.
        let mut rec = Recovery::new(Some(dir.join("recover")));
        assert!(docs.edit(EditOp::Insert(" newer"), None));
        let t0 = Instant::now();
        rec.poll(&docs, t0);
        rec.poll(&docs, t0 + Duration::from_secs(60));
        rec.flush();
        drop(rec);
        std::fs::remove_file(&file).unwrap();
        let want = vec!["draft newer".to_string(), "edited file text\n".to_string()];
        // Two starts that both die before writing anything new, then one that exits.
        for run in 0..3 {
            let mut docs = fresh();
            let mut rec = Recovery::new(Some(dir.join("recover")));
            let (_, _, remapped) = bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
            assert_eq!(texts(&docs), want, "run {run}");
            // The entries name distinct tabs.
            let mut names: Vec<(bool, u32)> = unsaved
                .iter()
                .map(|u| (u.path.is_some(), u.untitled))
                .collect();
            names.dedup();
            assert_eq!(names.len(), 2, "run {run}: {unsaved:?}");
            let tabs: Vec<TabState> = docs.tabs.iter().map(|d| d.tab_state()).collect();
            assert_eq!(Unsaved::prune(&unsaved, &tabs).len(), 2, "run {run}");
            // The file's draft took a new number once, and the session was told.
            assert_eq!(remapped, run == 0, "run {run}");
            if run == 2 {
                // Save As on the recovered draft drops its entry, and only its entry.
                let k = (0..docs.tabs.len())
                    .find(|&k| docs.tabs[k].ready().unwrap().buffer.rope() == "draft newer")
                    .unwrap();
                docs.activate(k);
                docs.save_as(k, &dir.join("saved.txt"), None, false)
                    .unwrap();
                let tabs: Vec<TabState> = docs.tabs.iter().map(|d| d.tab_state()).collect();
                let kept = Unsaved::prune(&unsaved, &tabs);
                assert_eq!(kept.len(), 1, "{kept:?}");
                rec.finish(&docs, true);
                unsaved = docs.write_backups(&backups).unwrap();
                assert_eq!(unsaved.len(), 1);
            }
        }
        // What is left on disk is the file's draft.
        let mut docs = fresh();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(texts(&docs), ["edited file text\n"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A start for the round 4 tests: the documents, as `two_drafts_survive_a_second_interruption`.
    fn r4_docs() -> Docs {
        let mut d = Docs::new(1254, Arc::new(|_| {}));
        d.prefs.restore_session = false;
        d
    }

    /// The texts of the modified tabs, sorted; tabs waiting for their text read it first.
    fn r4_texts(docs: &mut Docs) -> Vec<String> {
        for k in 0..docs.tabs.len() {
            if docs.tabs[k].ready().is_none() {
                docs.load_now(k, None, false);
            }
        }
        let mut t: Vec<String> = docs
            .tabs
            .iter()
            .filter(|d| d.modified())
            .map(|d| d.ready().unwrap().buffer.rope().to_string())
            .collect();
        t.sort();
        t
    }

    /// Writes the recovery copies of `docs` as a run that then dies does.
    fn r4_copies(docs: &Docs, rec: &mut crate::recovery::Recovery) {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        rec.poll(docs, t0);
        rec.poll(docs, t0 + Duration::from_secs(60));
        rec.flush();
    }

    fn r4_dir(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mdedit-r4-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let backups = dir.join("backup");
        std::fs::create_dir_all(&backups).unwrap();
        (dir, backups)
    }

    /// As an exit that writes its session does: the backups, then the removal of the others.
    fn r5_exit(docs: &Docs, backups: &Path) -> Vec<Unsaved> {
        let list = docs.write_backups(backups).unwrap();
        Docs::drop_stale_backups(backups, &list);
        list
    }

    /// A run that edits `file` (its backup kept at exit), then types on and dies once the
    /// recovery copy is written: the session list, the backup's text and the copy's.
    fn r5_backup_and_copy(dir: &Path, backups: &Path, file: &Path) -> Vec<Unsaved> {
        use crate::recovery::Recovery;
        let mut docs = r4_docs();
        let i = docs.open(file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("backup "), None));
        let unsaved = r5_exit(&docs, backups);
        // The copy is written later than the backup (the file times must differ).
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(docs.edit(EditOp::Insert("copy "), None));
        let mut rec = Recovery::new(Some(dir.join("recover")));
        r4_copies(&docs, &mut rec);
        unsaved
    }

    /// Audit 1 round 5, #1: the recovery copy is accepted at the start, then cannot be read
    /// when its tab loads. The tab does not take the older backup in its place; the copy is
    /// kept at exit, and the next start has its text.
    #[test]
    fn a_copy_locked_after_the_start_is_kept_for_the_next() {
        use crate::recovery::{Locked, Recovery};
        let (dir, backups) = r4_dir("r5-locked-copy");
        let file = dir.join("f.txt");
        std::fs::write(&file, "file\n").unwrap();
        let mut unsaved = r5_backup_and_copy(&dir, &backups, &file);
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        let k = docs.tabs.iter().position(|d| d.restore.is_some()).unwrap();
        let copy = docs.tabs[k].restore.clone().unwrap();
        assert_eq!(copy.parent(), Some(dir.join("recover").as_path()));
        let Some(lock) = Locked::new(&copy) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        docs.load_now(k, None, false);
        let d = &docs.tabs[k];
        assert_eq!(d.ready().unwrap().buffer.rope().to_string(), "file\n");
        assert!(d.modified() && d.restore.is_some() && d.ready().unwrap().read_only);
        drop(lock);
        // A normal exit.
        unsaved = r5_exit(&docs, &backups);
        rec.finish(&docs, true);
        assert!(copy.is_file(), "the copy is kept");
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["backup copy file\n"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 5, #2: a file tab whose backup cannot be read when it loads shows the file
    /// and takes no typing, so nothing typed can be lost behind the backup the exit keeps.
    #[test]
    fn a_tab_waiting_for_its_text_takes_no_typing() {
        use crate::recovery::{Locked, Recovery};
        let (dir, backups) = r4_dir("r5-locked-backup");
        let file = dir.join("f.txt");
        std::fs::write(&file, "file\n").unwrap();
        let mut docs = r4_docs();
        let i = docs.open(&file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("backup "), None));
        let mut unsaved = r5_exit(&docs, &backups);
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        let k = docs.tabs.iter().position(|d| d.restore.is_some()).unwrap();
        let backup = docs.tabs[k].restore.clone().unwrap();
        let Some(lock) = Locked::new(&backup) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        docs.load_now(k, None, false);
        docs.activate(k);
        assert!(!docs.edit(EditOp::Insert("typed "), None), "no typing");
        let name = docs.tabs[k].name();
        assert_eq!(
            docs.toast(Instant::now()).unwrap(),
            strings::waiting_text_toast(&name)
        );
        drop(lock);
        unsaved = r5_exit(&docs, &backups);
        rec.finish(&docs, true);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "backup file\n");
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["backup file\n"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 5, #3: an untitled draft's backup cannot be read at the start. It stays in
    /// the session's list through the pruning and the exit, and on disk, for the next start.
    #[test]
    fn an_untitled_backup_locked_at_the_start_is_kept() {
        use crate::recovery::{Locked, Recovery};
        let (dir, backups) = r4_dir("r5-locked-untitled");
        let mut docs = r4_docs();
        docs.new_untitled();
        assert!(docs.edit(EditOp::Insert("draft"), None));
        let mut unsaved = r5_exit(&docs, &backups);
        assert_eq!(unsaved.len(), 1);
        let backup = backups.join(&unsaved[0].file);
        let lock = Locked::new(&backup);
        if lock.is_none() {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert!(docs.tabs.iter().all(|d| !d.modified()));
        // The session's pruning keeps it.
        assert_eq!(docs.backups_needed(&unsaved), unsaved);
        drop(lock);
        // The exit keeps it.
        let kept = r5_exit(&docs, &backups);
        rec.finish(&docs, true);
        assert_eq!(kept, unsaved);
        assert!(backup.is_file());
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        let mut kept = kept;
        bring_back(&mut docs, &mut rec, &mut kept, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["draft"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 5, #4: the session cannot be written at exit. The exit does not go ahead
    /// (the user is asked, as when a backup cannot be written), the backups the old session
    /// names are untouched, and a copy of a tab still unsaved is kept by an exit that follows.
    #[test]
    fn an_exit_whose_session_cannot_be_written_keeps_everything() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("r5-exit-session");
        // The session file cannot be written: its place is a folder.
        let session = dir.join("session.ini");
        std::fs::create_dir_all(&session).unwrap();
        let mut app = app();
        app.save = true;
        app.session_path = Some(session.clone());
        // The old session names a backup of another draft.
        std::fs::write(backups.join("1.txt"), "older draft").unwrap();
        let old = Unsaved {
            file: "1.txt".into(),
            untitled: 3,
            path: None,
            draft: Some(77),
        };
        app.session.unsaved = vec![old.clone()];
        assert!(app.docs.edit(EditOp::Insert("new draft"), None));
        app.request(After::Exit);
        assert!(!app.exit, "not closed");
        assert_eq!(
            app.ui.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::Unsaved)
        );
        assert_eq!(app.session.unsaved, [old]);
        assert_eq!(
            std::fs::read_to_string(backups.join("1.txt")).unwrap(),
            "older draft"
        );
        // An exit whose session is not written keeps the copy of a tab with unsaved text.
        let mut rec = Recovery::new(Some(dir.join("recover")));
        r4_copies(&app.docs, &mut rec);
        rec.finish(&app.docs, false);
        assert_eq!(std::fs::read_dir(dir.join("recover")).unwrap().count(), 1);
        rec.finish(&app.docs, true);
        assert!(!dir.join("recover").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 5: a backup from before 1.1 (no draft id) and a session that cannot be
    /// written. Each start writes a recovery copy and dies; the next has one draft, not one more
    /// each time.
    #[test]
    fn a_legacy_backup_does_not_multiply_when_the_session_is_never_written() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("r5-legacy");
        std::fs::write(backups.join("1.txt"), "legacy draft").unwrap();
        let session = vec![Unsaved {
            file: "1.txt".into(),
            untitled: 1,
            path: None,
            draft: None,
        }];
        std::thread::sleep(std::time::Duration::from_millis(30));
        for run in 0..4 {
            let mut docs = r4_docs();
            let mut rec = Recovery::new(Some(dir.join("recover")));
            let mut unsaved = session.clone();
            bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
            assert_eq!(r4_texts(&mut docs), ["legacy draft"], "run {run}");
            r4_copies(&docs, &mut rec);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 5: a session write that failed wakes the window when it is due again, with
    /// nothing else to wake it.
    #[test]
    fn a_failed_session_write_wakes_the_window_to_try_again() {
        let mut app = app();
        let now = Instant::now();
        // Due before anything else would wake the window.
        let at = now + Duration::from_micros(1);
        assert!(app.next_wake(now).is_none_or(|t| t > at));
        app.session_retry = Some(at);
        assert_eq!(app.next_wake(now), Some(at));
    }

    /// Audit 1 round 6: a tab whose recovery copy could not be read is read-only; once the copy
    /// can be read, Reload (Discard asked and taken) puts the copy's text back and the tab is
    /// editable again, so the recovery look keeps its copy and a crash after it loses nothing.
    #[test]
    fn a_reload_that_puts_the_waiting_text_back_keeps_its_copy() {
        use crate::recovery::{Locked, Recovery};
        let (dir, backups) = r4_dir("r6-reload");
        let file = dir.join("f.txt");
        std::fs::write(&file, "file\n").unwrap();
        let mut unsaved = r5_backup_and_copy(&dir, &backups, &file);
        let mut app = app();
        app.docs = r4_docs();
        app.recovery = Recovery::new(Some(dir.join("recover")));
        bring_back(
            &mut app.docs,
            &mut app.recovery,
            &mut unsaved,
            Some(&backups),
        );
        let k = app
            .docs
            .tabs
            .iter()
            .position(|d| d.restore.is_some())
            .unwrap();
        let copy = app.docs.tabs[k].restore.clone().unwrap();
        let Some(lock) = Locked::new(&copy) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        app.docs.load_now(k, None, false);
        assert!(app.docs.tabs[k].ready().unwrap().read_only);
        drop(lock);
        // Reload, through its question.
        app.docs.activate(k);
        let id = app.docs.tabs[k].id;
        app.request(After::Reload(id));
        assert_eq!(
            app.ui.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::Discard)
        );
        app.answer(0);
        let until = Instant::now() + Duration::from_secs(10);
        while app.docs.tabs[k].is_loading() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
            app.docs.drain_loads(None, false);
        }
        let d = &app.docs.tabs[k];
        let r = d.ready().unwrap();
        assert_eq!(r.buffer.rope().to_string(), "backup copy file\n");
        assert!(!r.read_only && d.restore.is_none() && d.modified());
        // The recovery look keeps a copy of it; then the window dies.
        r4_copies(&app.docs, &mut app.recovery);
        drop(app);
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["backup copy file\n"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 6: an exit cancelled after the session could not be written leaves the
    /// state as last written, with a retry due. When it is due, the write is made all the same:
    /// failing, it is due again later (never left in the past to wake the loop at once); written,
    /// it is done.
    #[test]
    fn a_due_retry_is_made_when_nothing_changed_since() {
        let (dir, _) = r4_dir("r6-retry");
        let session = dir.join("session.ini");
        let mut app = app();
        app.save = true;
        app.session_path = Some(session.clone());
        assert!(app.save_session());
        // The session cannot be written now; an exit tries, and is cancelled.
        std::fs::remove_file(&session).unwrap();
        std::fs::create_dir_all(&session).unwrap();
        assert!(app.docs.edit(EditOp::Insert("x"), None));
        app.request(After::Exit);
        assert!(!app.exit && app.session_retry.is_some());
        app.answer(2);
        assert!(!app.exit);
        assert_eq!(
            app.session_sig(),
            app.saved_sig,
            "the state as last written"
        );
        // Due: tried again, and due again later.
        app.session_retry = Some(Instant::now() - Duration::from_millis(1));
        app.persist_if_changed();
        assert!(app.session_retry.is_some_and(|t| t > Instant::now()));
        // Writable again: done.
        std::fs::remove_dir_all(&session).unwrap();
        app.session_retry = Some(Instant::now() - Duration::from_millis(1));
        app.persist_if_changed();
        assert_eq!(app.session_retry, None);
        assert!(session.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 4, #1 and #9: the session cannot be written at any start, so every start
    /// reads the entries the first exit wrote, while each start writes recovery copies of its
    /// own before it dies. Both drafts come back once each, every time.
    #[test]
    fn drafts_survive_starts_whose_session_is_never_written() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("no-session");
        let file = dir.join("gone.txt");
        std::fs::write(&file, "file text\n").unwrap();
        let mut docs = r4_docs();
        let i = docs.open(&file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("edited "), None));
        let u = docs.new_untitled();
        docs.activate(u);
        assert!(docs.edit(EditOp::Insert("draft"), None));
        let first = docs.write_backups(&backups).unwrap();
        assert_eq!(first.len(), 2);
        // The second run types on in the untitled draft, writes its copy, and dies; the file
        // goes, so the next start gives the file's draft another name.
        let mut rec = Recovery::new(Some(dir.join("recover")));
        assert!(docs.edit(EditOp::Insert(" newer"), None));
        r4_copies(&docs, &mut rec);
        drop(rec);
        std::fs::remove_file(&file).unwrap();
        let want = vec!["draft newer".to_string(), "edited file text\n".to_string()];
        for run in 0..4 {
            let mut unsaved = first.clone();
            let mut docs = r4_docs();
            let mut rec = Recovery::new(Some(dir.join("recover")));
            bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
            assert_eq!(r4_texts(&mut docs), want, "run {run}");
            r4_copies(&docs, &mut rec);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 4, #2: a recovery copy whose header reads but whose text does not (here
    /// not UTF-8) gives way to the backup of the same draft, for a file and for a new document.
    #[test]
    fn a_copy_whose_text_cannot_be_read_gives_way_to_its_backup() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("bad-copy");
        let file = dir.join("f.txt");
        std::fs::write(&file, "file text\n").unwrap();
        let mut docs = r4_docs();
        let i = docs.open(&file);
        docs.load_now(i, None, false);
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("backup "), None));
        let u = docs.new_untitled();
        docs.activate(u);
        assert!(docs.edit(EditOp::Insert("draft"), None));
        let mut unsaved = docs.write_backups(&backups).unwrap();
        // A later run types more in both and dies; its copies are then damaged.
        let mut rec = Recovery::new(Some(dir.join("recover")));
        assert!(docs.edit(EditOp::Insert(" newer"), None));
        docs.activate(i);
        assert!(docs.edit(EditOp::Insert("newer "), None));
        r4_copies(&docs, &mut rec);
        drop(rec);
        let mut damaged = 0;
        for e in std::fs::read_dir(dir.join("recover")).unwrap().flatten() {
            let mut data = std::fs::read(e.path()).unwrap();
            *data.last_mut().unwrap() = 0xff;
            std::fs::write(e.path(), data).unwrap();
            damaged += 1;
        }
        assert_eq!(damaged, 2);
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(
            r4_texts(&mut docs),
            ["backup file text\n".to_string(), "draft".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 4, #5: sessions from before 1.1 with two entries both numbered 1 (round 3
    /// could leave them) and one copy numbered 1. Which entry the copy stands for is not
    /// certain, so all three texts come back.
    #[test]
    fn two_old_entries_with_one_number_and_a_copy_all_come_back() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("same-number");
        std::fs::write(backups.join("1.txt"), "first").unwrap();
        std::fs::write(backups.join("2.txt"), "second").unwrap();
        let entry = |file: &str| Unsaved {
            file: file.into(),
            untitled: 1,
            path: None,
            draft: None,
        };
        let mut unsaved = vec![entry("1.txt"), entry("2.txt")];
        let h = mdedit_core::recovery::Header {
            path: None,
            untitled: 1,
            encoding: "UTF-8".into(),
            eol: "Unix (LF)".into(),
            disk: None,
            draft: None,
            bytes: 0,
        };
        let rope = ropey::Rope::from_str("copy");
        mdedit_core::recovery::write(&dir.join("recover"), "7-1.rec", &h, &rope).unwrap();
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["copy", "first", "second"]);
        // Each entry now names a draft of its own.
        let tabs: Vec<TabState> = docs.tabs.iter().map(|d| d.tab_state()).collect();
        assert_eq!(Unsaved::prune(&unsaved, &tabs).len(), 2);
        assert_ne!(unsaved[0].draft, unsaved[1].draft);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 1 round 4, #4: a copy from before 1.1 that is older than the backup of the same
    /// file (a later exit wrote the backup) does not hide the backup's newer text.
    #[test]
    fn an_old_copy_older_than_the_backup_hides_nothing() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("older-copy");
        let file = dir.join("f.txt");
        std::fs::write(&file, "file\n").unwrap();
        let h = mdedit_core::recovery::Header {
            path: Some(file.clone()),
            untitled: 0,
            encoding: "UTF-8".into(),
            eol: "Unix (LF)".into(),
            disk: None,
            draft: None,
            bytes: 0,
        };
        let rope = ropey::Rope::from_str("older");
        mdedit_core::recovery::write(&dir.join("recover"), "7-1.rec", &h, &rope).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(backups.join("1.txt"), "newer").unwrap();
        let mut unsaved = vec![Unsaved {
            file: "1.txt".into(),
            untitled: 0,
            path: Some(file.clone()),
            draft: None,
        }];
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["newer", "older"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The saved window size is the content size: a window started at the saved size, grown by
    /// the shadow's margin as `Shadow::prepare` does (logical `EXTENT` each side) and read back
    /// through the margin (device `ceil(EXTENT * scale)` each side), saves the same size, at every
    /// scale and however often it is restarted.
    #[test]
    fn the_saved_size_does_not_grow_by_the_margin() {
        use mdshared_ui::shadow::EXTENT;
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let mut saved = (1100u32, 700u32);
            for _ in 0..5 {
                let surface = |l: u32| ((l as f64 + 2.0 * EXTENT) * scale).round() as u32;
                let margin = (EXTENT * scale).ceil() as u32;
                let content = (surface(saved.0) - 2 * margin, surface(saved.1) - 2 * margin);
                saved = logical_size(content, scale);
            }
            assert_eq!(saved, (1100, 700), "scale {scale}");
        }
        // Without a margin (Windows, KWin) the content is the surface and nothing changes.
        assert_eq!(logical_size((1650, 1050), 1.5), (1100, 700));
        assert_eq!(app().content_size(1234, 567), (1234, 567));
        assert_eq!(app().content_size(0, 0), (1, 1));
    }

    /// `--frame` puts the shadow margin around the composed content and cuts its corners: the
    /// corner pixel is the backdrop with a shadow, the middle is the content, and the picture is
    /// larger by the margin on each side. Square corners keep the content's corner.
    #[test]
    fn a_frame_shot_cuts_the_corners() {
        let mut content = Bitmap::new(400, 240);
        content.clear([0x20, 0x40, 0x60]);
        for px in content.pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        for scale in [1.0, 2.0] {
            let content = if scale == 1.0 {
                content.clone()
            } else {
                let mut c = Bitmap::new(800, 480);
                c.clear([0x20, 0x40, 0x60]);
                c
            };
            let m = (mdshared_ui::shadow::EXTENT * scale).ceil() as u32;
            for dark in [false, true] {
                let round = frame_of(&content, Corners::Round, scale, dark);
                let square = frame_of(&content, Corners::Square, scale, dark);
                assert_eq!(
                    (round.width, round.height),
                    (content.width + 2 * m, content.height + 2 * m)
                );
                let at = |b: &Bitmap, x: u32, y: u32| {
                    let o = ((y * b.width + x) * 4) as usize;
                    [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
                };
                let own = [0x20, 0x40, 0x60];
                // The middle is the content either way; the content's corner pixel is its colour
                // when square and not when round.
                assert_eq!(at(&round, round.width / 2, round.height / 2), own);
                assert_eq!(at(&square, m, m), own);
                assert_ne!(at(&round, m, m), own, "dark {dark} scale {scale}");
                // The straight edge is not touched by the rounding.
                assert_eq!(at(&round, m + 60, m), own);
                assert_eq!(at(&round, m, m + 60), own);
            }
        }
    }

    /// The edge hit test has no lower bound: in the outer band (negative content coordinates with
    /// the client-drawn margin) a resize still starts, on every edge and corner.
    #[test]
    fn the_resize_band_reaches_outside_the_content() {
        use winit::window::ResizeDirection as D;
        let edge = mdshared_ui::window::edge_at;
        assert_eq!(edge(-4.0, 300.0, 800.0, 600.0), Some(D::West));
        assert_eq!(edge(400.0, -5.0, 800.0, 600.0), Some(D::North));
        assert_eq!(edge(-5.0, -5.0, 800.0, 600.0), Some(D::NorthWest));
        assert_eq!(edge(804.0, 603.0, 800.0, 600.0), Some(D::SouthEast));
        assert_eq!(edge(400.0, 300.0, 800.0, 600.0), None);
    }

    /// In a restored window the vertical scrollbar at the right edge can be grabbed: the resize
    /// band over its track is only the outermost pixels, which the thumb does not cover, and the
    /// rest of the right edge, the corners and the other edges still resize.
    #[test]
    fn the_scrollbar_at_the_right_edge_is_not_covered_by_the_resize_band() {
        use super::files_tests::{app, open_now, scratch};
        use winit::window::ResizeDirection as D;
        let dir = scratch("band");
        let long: String = (0..400)
            .map(|i| {
                format!(
                    "line {i}
"
                )
            })
            .collect();
        std::fs::write(dir.join("long.txt"), long).unwrap();
        let mut a = app();
        open_now(&mut a, &dir.join("long.txt"));
        a.compose();
        let (w, h) = a.logical();
        let (_, track) = {
            let r = a.areas.text;
            (
                r,
                a.hit_rect(Hit::ScrollBar(Scroller::Text))
                    .expect("a scrollbar"),
            )
        };
        assert!(
            (track.right() - w).abs() < 0.5,
            "the bar is at the window's edge"
        );
        let y = track.cy();
        // Where the thumb is drawn (3 to 11 px from the edge) the press goes to the bar.
        for dx in [4.0, 6.0, 7.5, 11.0] {
            assert_eq!(a.resize_band(w - dx, y), None, "{dx} px from the edge");
            assert_eq!(a.hit_at(w - dx, y), Some(Hit::ScrollBar(Scroller::Text)));
        }
        // The outermost pixels still resize, and so do the corners and the other edges.
        assert_eq!(a.resize_band(w - 1.0, y), Some(D::East));
        assert_eq!(a.resize_band(w - 6.0, h - 4.0), Some(D::SouthEast));
        assert_eq!(a.resize_band(w - 6.0, 2.0), Some(D::NorthEast));
        assert_eq!(a.resize_band(2.0, y), Some(D::West));
        assert_eq!(a.resize_band(w / 2.0, h - 2.0), Some(D::South));
        // With no scrollbar beside the point the old band stands.
        let above = a.areas.title.cy();
        assert_eq!(a.resize_band(w - 6.0, above.max(14.0)), Some(D::East));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every pixel of a composed frame has alpha 255: the client-drawn shadow's surface honours
    /// alpha, so a content pixel below it would show the desktop through the window.
    #[test]
    fn a_composed_frame_is_opaque() {
        let mut app = app();
        app.size = (900, 600);
        app.compose();
        let bad = |a: &App| {
            a.screen
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] != 255)
                .count()
        };
        assert_eq!(bad(&app), 0);
        app.size = (700, 500);
        app.scale = 1.5;
        app.compose();
        assert_eq!(bad(&app), 0);
    }

    /// Every layout of a split view tiles the window: with the screen painted in a colour no
    /// region uses first, nothing of it is left after a full compose. The second pane at the
    /// left and at the right, with and without a minimap beside either pane (a pane too narrow
    /// for one goes without), two files and one file in both panes.
    #[test]
    fn a_split_view_leaves_no_pixel_unpainted() {
        const SENTINEL: [u8; 4] = [0xFE, 0x01, 0xFD, 0xFF];
        for same_file in [false, true] {
            for other_left in [false, true] {
                for minimap in [false, true] {
                    for ratio in [0.3, 0.5, 0.7] {
                        for (size, scale) in [((1280, 800), 1.0), ((1000, 700), 1.5)] {
                            let mut app = app();
                            app.docs.new_untitled();
                            let other = app.docs.tabs[0].id;
                            app.docs.minimap = minimap;
                            if same_file {
                                assert!(app.docs.show_in_other_pane());
                            } else {
                                app.docs.set_other(other, other_left);
                            }
                            app.docs.other_left = other_left;
                            app.docs.split_ratio = ratio;
                            app.size = size;
                            app.scale = scale;
                            app.compose();
                            assert!(app.areas.other.is_some());
                            for px in app.screen.pixels.as_chunks_mut::<4>().0 {
                                *px = SENTINEL;
                            }
                            app.full = true;
                            app.compose();
                            let left = app
                                .screen
                                .pixels
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .enumerate()
                                .filter(|(_, p)| **p == SENTINEL)
                                .map(|(i, _)| {
                                    (i % app.screen.width as usize, i / app.screen.width as usize)
                                })
                                .collect::<Vec<_>>();
                            assert!(
                                left.is_empty(),
                                "same_file {same_file}, other_left {other_left}, minimap {minimap}, \
                                 ratio {ratio}, scale {scale}: {} unpainted, from {:?} to {:?}",
                                left.len(),
                                left.first(),
                                left.last()
                            );
                        }
                    }
                }
            }
        }
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            let (key, typed) = match c {
                '\n' => (KeyName::Enter, None),
                '\u{8}' => (KeyName::Backspace, None),
                c => (KeyName::Char(c), Some(c.to_string())),
            };
            app.key_pressed(Key::Name(key), typed.as_deref());
        }
    }

    fn text(app: &App) -> String {
        let r = app.docs.active_ready().unwrap();
        let mut s = String::new();
        r.buffer.text(0..r.buffer.len_bytes(), &mut s);
        s
    }

    #[test]
    fn a_macro_replays_typing_help_to_the_same_result() {
        let mut a = app();
        // Record: a bracket (paired), a letter, then Enter between the pair.
        a.macros.recording = Some(Vec::new());
        type_text(&mut a, "{a");
        a.key_pressed(Key::Name(KeyName::Right), None);
        type_text(&mut a, "\n");
        let recorded = text(&a);
        // A new document ends its lines with the platform's line ending (CRLF on Windows).
        let eol = a
            .docs
            .active_ready()
            .unwrap()
            .info
            .eol
            .dominant()
            .to_string();
        assert_eq!(recorded, format!("{{a}}{eol}"));
        a.macros.finish();
        assert!(!a.macros.steps.is_empty());
        // Replay at the end of the text: the keys do what they did, help included.
        a.docs.edit(crate::docs::EditOp::Insert("\n"), None);
        let before = text(&a);
        a.play_macro(false);
        let after = text(&a);
        assert_eq!(&after[before.len()..], format!("{{a}}{eol}"));
    }

    #[test]
    fn a_setting_applies_to_the_open_documents_and_is_kept_for_the_session_file() {
        use crate::app::modal::{AUTO_PAIR, TRIM_ON_SAVE};
        use mdshared_ui::settings::Value;
        let mut a = app();
        type_text(&mut a, "(");
        assert_eq!(text(&a), "()");
        a.apply_setting(AUTO_PAIR, Value::Bool(false));
        assert!(!a.docs.prefs.auto_pair);
        a.apply_setting(TRIM_ON_SAVE, Value::Bool(true));
        // The open document follows at once: a bracket is a bracket now.
        type_text(&mut a, "[");
        assert_eq!(text(&a), "([)");
        // The session file carries them, and the next start reads them back.
        let file = a.session.serialize();
        assert!(file.contains("[preferences]") && file.contains("auto_pair=0"));
        let back = Session::parse(&file);
        assert!(!back.prefs.auto_pair && back.prefs.trim_on_save);
        // Opening the form builds its rows from them.
        a.open_settings();
        assert!(a.ui.settings.is_some());
        a.close_settings();
        assert!(a.ui.settings.is_none());
    }

    /// Audit 2: Close All, "Don't save" on the first tab while the second's question is open,
    /// then Cancel. In between, the loop turns: the first tab's recovery copy stays, and so does
    /// the backup the session lists for it.
    #[test]
    fn dont_save_then_cancel_keeps_the_first_tabs_copy_and_backup_meanwhile() {
        use crate::recovery::Recovery;
        use std::time::{Duration, Instant};
        let (dir, backups) = r4_dir("a2-discard");
        let session = dir.join("session.ini");
        let mut app = app();
        app.save = true;
        app.session_path = Some(session.clone());
        app.recovery = Recovery::new(Some(dir.join("recover")));
        assert!(app.docs.edit(EditOp::Insert("first"), None));
        let first = app.docs.tabs[0].id;
        let k = app.docs.new_untitled();
        app.docs.activate(k);
        assert!(app.docs.edit(EditOp::Insert("second"), None));
        r4_copies(&app.docs, &mut app.recovery);
        let count = || std::fs::read_dir(dir.join("recover")).map_or(0, |d| d.count());
        assert_eq!(count(), 2);
        app.request(After::CloseAll);
        assert_eq!(
            app.ui.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::Unsaved)
        );
        app.answer(1);
        assert_eq!(
            app.ui.dialog.as_ref().map(|d| d.kind),
            Some(DialogKind::Unsaved)
        );
        let i = app.docs.index_of_id(first).unwrap();
        let state = app.docs.tabs[i].tab_state();
        assert!(
            state.modified,
            "the session's pruning still sees the first tab's text"
        );
        let t0 = Instant::now();
        app.recovery.poll(&app.docs, t0);
        app.recovery.poll(&app.docs, t0 + Duration::from_secs(60));
        app.recovery.flush();
        assert_eq!(
            count(),
            2,
            "the first tab's copy is kept while the question is open"
        );
        app.answer(2);
        assert_eq!(app.docs.tabs.len(), 2);
        let i = app.docs.index_of_id(first).unwrap();
        assert!(app.docs.tabs[i].modified());
        let _ = backups;
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 2: `--exit-after-ms` (and the other timed runs) end as the user's exit does: the
    /// unsaved text is kept as a backup the session lists.
    #[test]
    fn a_timed_exit_keeps_the_unsaved_text() {
        let (dir, backups) = r4_dir("a2-timed");
        let session = dir.join("session.ini");
        let mut app = app();
        app.save = true;
        app.session_path = Some(session.clone());
        assert!(app.docs.edit(EditOp::Insert("typed in a timed run"), None));
        app.exit_due = Some(Instant::now());
        app.timers(Instant::now() + Duration::from_millis(1));
        assert!(app.exit);
        let listed = Session::read(&session).unwrap().unsaved;
        assert_eq!(listed.len(), 1);
        assert_eq!(
            std::fs::read_to_string(backups.join(&listed[0].file)).unwrap(),
            "typed in a timed run"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 2: the exit path itself keeps the recovery copy of unsaved text when the session
    /// cannot be written (the round-5 fix was tested on `Recovery::finish` alone).
    #[test]
    fn an_exit_whose_session_write_fails_keeps_the_recovery_copy() {
        use crate::recovery::Recovery;
        let (dir, _backups) = r4_dir("a2-exit-copy");
        // The session's folder is a file: nothing can be written there.
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, "a file").unwrap();
        let mut app = app();
        app.save = true;
        app.session_path = Some(blocker.join("session.ini"));
        app.recovery = Recovery::new(Some(dir.join("recover")));
        assert!(app.docs.edit(EditOp::Insert("only here"), None));
        r4_copies(&app.docs, &mut app.recovery);
        let count = || std::fs::read_dir(dir.join("recover")).map_or(0, |d| d.count());
        assert_eq!(count(), 1);
        app.finish_session(false);
        assert_eq!(count(), 1, "the copy is the only place the text is");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The owner's setting: tabs looked at for less than n seconds (focused time, added up
    /// across runs) are left out at start; the tab that was showing, pinned ones, ones with
    /// unsaved text and ones with no count from before always come back.
    #[test]
    fn tabs_barely_looked_at_are_left_out_at_start_when_asked() {
        use crate::session::Pin;
        let p = |n: &str| PathBuf::from(format!("C:/t/{n}.txt"));
        let mut s = Session {
            tabs: ["a", "b", "c", "d", "e", "f"].map(p).to_vec(),
            active: 0,
            pinned: vec![Pin::File(p("e"))],
            focus: vec![
                (p("a"), 3),
                (p("b"), 3),
                (p("c"), 50),
                (p("e"), 2),
                (p("f"), 1),
            ],
            unsaved: vec![Unsaved {
                file: "1.txt".into(),
                untitled: 0,
                path: Some(p("f")),
                draft: None,
            }],
            ..Default::default()
        };
        s.prefs.brief_secs = 10;
        let out = |s: &Session| -> Vec<usize> { (0..6).filter(|&i| barely_seen(s, i)).collect() };
        // Off (the default): every tab comes back.
        assert!(out(&s).is_empty());
        s.prefs.skip_brief = true;
        // a showing, c long enough, d no count, e pinned, f unsaved: only b is left out.
        assert_eq!(out(&s), [1]);
        // The count goes through the session file.
        let back = Session::parse(&s.serialize());
        assert_eq!(back.focus, s.focus);
        assert_eq!(out(&back), [1]);
        // With the second switch the tab that was showing counts like the rest: a goes too,
        // while the pinned tab and the one with unsaved text still come back.
        s.prefs.brief_last = true;
        assert_eq!(out(&s), [0, 1]);
        let back = Session::parse(&s.serialize());
        assert!(back.prefs.brief_last, "the switch goes through the session");
        assert_eq!(out(&back), [0, 1]);
        // It does nothing on its own: the rule has to be on.
        s.prefs.skip_brief = false;
        assert!(out(&s).is_empty());
    }

    /// The face the left pane showed is kept in the session and comes back with the pane; the
    /// command line's own ask for the pane (`--files`, a folder to open) wins over it.
    #[test]
    fn the_left_pane_comes_back_at_start_with_the_face_it_had() {
        use crate::ui::PaneFace;
        let (dir, _backups) = r4_dir("pane-face");
        let path = dir.join("session.ini");
        let mut app = app();
        app.save = true;
        app.session_path = Some(path.clone());
        app.ui.set_pane_face(PaneFace::Notes);
        assert!(app.save_session());
        let back = Session::read(&path).unwrap();
        assert_eq!((back.files, back.pane), (Some(true), Some(PaneFace::Notes)));
        // The function list is kept too (it used to leave the pane shut).
        app.ui.set_pane_face(PaneFace::Functions);
        assert!(app.save_session());
        let back = Session::read(&path).unwrap();
        assert_eq!(
            (back.files, back.pane),
            (Some(true), Some(PaneFace::Functions))
        );

        let restored = |session: &Session, args: &Args| {
            let mut ui = Ui::new();
            restore_pane(&mut ui, session, args);
            (ui.panes.files, ui.pane_face())
        };
        let none = Args::default();
        assert_eq!(restored(&back, &none), (true, PaneFace::Functions));
        let notes = Session {
            pane: Some(PaneFace::Notes),
            ..back.clone()
        };
        assert_eq!(restored(&notes, &none), (true, PaneFace::Notes));
        // A pane that was shut stays shut, whatever face it had.
        let shut = Session {
            files: Some(false),
            ..notes.clone()
        };
        assert_eq!(restored(&shut, &none), (false, PaneFace::Files));
        // A session from before the face was kept: the tree.
        let old = Session {
            pane: None,
            ..notes.clone()
        };
        assert_eq!(restored(&old, &none), (true, PaneFace::Files));
        // `--files` asks for the tree.
        let files = Args {
            files_pane: Some(true),
            ..Args::default()
        };
        assert_eq!(restored(&notes, &files), (true, PaneFace::Files));
        // So does a folder given to open.
        let folder = Args {
            files: vec![dir.clone()],
            ..Args::default()
        };
        assert_eq!(restored(&notes, &folder), (true, PaneFace::Files));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Review of #53, F19: `--notes` opens the notes pane on a plain launch, with no session
    /// and no position to go to; its rows are read on the first tick, as a pane that came back.
    #[test]
    fn notes_on_the_command_line_opens_the_notes_pane_at_start() {
        let args = Args::parse(["--no-session".to_string(), "--notes".to_string()]);
        let mut ui = Ui::new();
        restore_pane(&mut ui, &Session::default(), &args);
        assert!(ui.panes.files, "the left pane is open");
        assert!(ui.library.on, "on the notes");
    }

    /// The library is not read at start: a pane that comes back showing it reads it on the
    /// first tick of the loop, which is also when its rows are made.
    #[test]
    fn a_library_pane_that_came_back_is_read_on_its_first_tick_not_at_start() {
        use crate::ui::PaneFace;
        let (dir, _backups) = r4_dir("pane-lazy");
        let lib = dir.join("library");
        std::fs::create_dir_all(&lib).unwrap();
        let note = dir.join("n.md");
        std::fs::write(&note, "# N\n").unwrap();
        std::fs::write(
            lib.join("notes.md"),
            format!(
                "# Notes\n\n- {}\n",
                note.to_string_lossy().replace('\\', "/")
            ),
        )
        .unwrap();
        let mut app = app();
        app.session_path = Some(dir.join("settings.ini"));
        let session = Session {
            files: Some(true),
            pane: Some(PaneFace::Notes),
            ..Session::default()
        };
        restore_pane(&mut app.ui, &session, &Args::default());
        assert!(app.ui.library.on);
        assert!(app.docs.library.groups.is_empty(), "nothing read yet");
        assert!(app.ui.library.rows.is_empty());
        app.library_tick(Instant::now());
        assert_eq!(app.ui.library.rows.len(), 2, "the group and its note");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The session written carries each file tab's focused seconds, read back at the next start.
    #[test]
    fn the_session_keeps_each_file_tab_s_focused_time() {
        let (dir, _backups) = r4_dir("focus-save");
        let file = dir.join("f.txt");
        std::fs::write(&file, "text").unwrap();
        let mut app = app();
        app.save = true;
        app.session_path = Some(dir.join("session.ini"));
        let k = app.docs.add_pending(&file);
        app.docs.tabs[k].focus_ms = Some(12_345);
        assert!(app.save_session());
        let back = Session::read(&dir.join("session.ini")).unwrap();
        assert_eq!(back.focus.len(), 1);
        // The tab holds the file's canonical path (/private/var on macOS, a long name on Windows).
        let held = app.docs.tabs[k].path.clone().unwrap();
        assert!(mdshared_app::paths::same_path(&back.focus[0].0, &held));
        assert_eq!(back.focus[0].1, 12);
        let mut docs = r4_docs();
        docs.add_pending(&file);
        docs.start_focus(&back);
        assert_eq!(docs.tabs[0].focus_ms, Some(12_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Focused time is counted for the tab in front while the window has the focus, and only
    /// then; a tab from before the count has none until it is shown.
    #[test]
    fn focused_time_counts_only_the_tab_in_front_of_a_focused_window() {
        use std::time::{Duration, Instant};
        let mut docs = r4_docs();
        let a = docs.new_untitled();
        let b = docs.new_untitled();
        let (ida, idb) = (docs.tabs[a].id, docs.tabs[b].id);
        docs.tabs[b].focus_ms = None;
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        docs.focus_tick(Some(ida), at(0));
        docs.focus_tick(Some(ida), at(2));
        // The window loses the focus (another program, minimized): a's clock stops.
        docs.focus_tick(None, at(3));
        docs.focus_tick(None, at(60));
        assert_eq!(docs.tabs[a].focus_ms, Some(3000));
        assert_eq!(docs.tabs[b].focus_ms, None);
        // Back, on b: a session write in between counts b so far.
        docs.focus_tick(Some(idb), at(60));
        docs.focus_flush(at(65));
        assert_eq!(docs.tabs[b].focus_ms, Some(5000));
        docs.focus_tick(Some(ida), at(70));
        assert_eq!(docs.tabs[b].focus_ms, Some(10_000));
        assert_eq!(docs.tabs[a].focus_ms, Some(3000));
    }

    /// Audit 2: an exit that wrote the backups and the session, then stopped before it removed
    /// the recovery copies (a crash, power lost): the next start opens the text once.
    #[test]
    fn a_crash_after_the_backups_were_written_brings_the_text_back_once() {
        use crate::recovery::Recovery;
        let (dir, backups) = r4_dir("a2-dup");
        let mut app = app();
        app.save = true;
        app.session_path = Some(dir.join("session.ini"));
        app.recovery = Recovery::new(Some(dir.join("recover")));
        assert!(app.docs.edit(EditOp::Insert("only here"), None));
        r4_copies(&app.docs, &mut app.recovery);
        // The backup is written after the copy, so it is the newer file.
        std::thread::sleep(std::time::Duration::from_millis(50));
        app.request(After::Exit);
        assert!(app.exit);
        assert_eq!(std::fs::read_dir(dir.join("recover")).unwrap().count(), 1);
        drop(app);
        // The next start.
        let mut session = Session::read(&dir.join("session.ini")).unwrap();
        assert_eq!(session.unsaved.len(), 1);
        let mut docs = r4_docs();
        let mut rec = Recovery::new(Some(dir.join("recover")));
        bring_back(&mut docs, &mut rec, &mut session.unsaved, Some(&backups));
        assert_eq!(r4_texts(&mut docs), ["only here"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Audit 2: while a tab waits for its copy (the copy could not be read yet), the recovery
    /// look leaves the copy alone: it is the only place that text is.
    #[test]
    fn the_recovery_look_leaves_a_waiting_tabs_copy_alone() {
        use crate::recovery::{Locked, Recovery};
        let (dir, backups) = r4_dir("a2-waiting");
        let file = dir.join("f.txt");
        std::fs::write(
            &file, "file
",
        )
        .unwrap();
        let mut unsaved = r5_backup_and_copy(&dir, &backups, &file);
        let mut app = app();
        app.docs = r4_docs();
        app.recovery = Recovery::new(Some(dir.join("recover")));
        bring_back(
            &mut app.docs,
            &mut app.recovery,
            &mut unsaved,
            Some(&backups),
        );
        let k = app
            .docs
            .tabs
            .iter()
            .position(|d| d.restore.is_some())
            .unwrap();
        let copy = app.docs.tabs[k].restore.clone().unwrap();
        let Some(lock) = Locked::new(&copy) else {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        };
        app.docs.load_now(k, None, false);
        assert!(app.docs.tabs[k].restore.is_some());
        r4_copies(&app.docs, &mut app.recovery);
        drop(lock);
        assert!(copy.is_file(), "the waiting tab's copy is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
