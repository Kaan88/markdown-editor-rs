//! The window's own state apart from the documents: regions, hits, drags, popups, dialogs, the
//! Files pane and the find box. Drawing code reads it; the event loop in `app.rs` changes it.

use crate::commands::CommandId;
use crate::session::ThemeChoice;
use crate::status::STATUS_H;
use mdedit_core::encoding::Encoding;
use mdedit_core::find::FindOptions;
use mdedit_highlight::DocId;
use mdshared_ui::gfx::Painter;
use mdshared_ui::gfx::Rect;
use mdshared_ui::keys::KeyName;
use mdshared_ui::menu::Menu;
#[cfg(test)]
use mdshared_ui::submenu::Node;
use mdshared_ui::submenu::{Cascade, MarkedNode, Outcome};
use mdshared_ui::textfield::TextField;
use mdshared_ui::tree::{FileTree, Row as FileRow, Rules};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub use mdshared_ui::chrome::{BAR_H, TITLE_H};
pub const PANE_MIN: f32 = 160.0;
pub const PANE_MAX: f32 = 480.0;
pub const PANE_DEFAULT: f32 = 250.0;
/// Below this the text would be too narrow; the Files pane gives way first.
pub const PAGE_MIN: f32 = 360.0;
/// The height of the replace strip under the command bar.
pub const REPLACE_H: f32 = 40.0;

/// The options of a search, as the strip's toggles and the find box's menu name them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum FindOpt {
    Case,
    Word,
    Regex,
}

/// The two text boxes of the bar: the query and what replaces it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum BarField {
    Find,
    Replace,
    /// The line to go to, typed in the find box's place while it has the keyboard.
    Goto,
    /// The results panel's replacement box.
    ResultsReplace,
    /// The results panel's boxes for the folder and the kinds of file a search looks in.
    ResultsFolder,
    ResultsKinds,
    /// The box the notes library's pane draws over a row, for a name being typed.
    Library,
}

impl BarField {
    pub fn hit(self) -> Hit {
        match self {
            BarField::Find | BarField::Goto => Hit::Find,
            BarField::Replace => Hit::Replace,
            BarField::ResultsReplace => Hit::ResultsReplace,
            BarField::ResultsFolder => Hit::ResultsFolder,
            BarField::ResultsKinds => Hit::ResultsKinds,
            BarField::Library => Hit::LibraryField,
        }
    }
}

/// What can scroll with a scrollbar.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Scroller {
    /// The text, vertically.
    Text,
    /// The text, horizontally.
    TextH,
    Files,
    Dialog,
    /// The results panel's list.
    Results,
    /// The second pane's text, vertically and horizontally.
    OtherText,
    OtherTextH,
    /// The preview page when it fills the text area (visual editing), vertically.
    Page,
}

/// A scroll bar of the main window that a left press was taken on, from the press to its
/// release (`app/bars.rs`): the scroller, and what the window showed when it was pressed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BarHold {
    pub target: Scroller,
    pub shown: Shown,
}

/// What the window shows where its bars scroll: the active tab, the second pane's tab, that
/// pane's side, whether both panes show one document, and which list the left pane shows (the
/// outline, the notes). A held bar whose window shows something else lets go rather than scroll
/// it (review of #46, 1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shown {
    pub active: Option<DocId>,
    pub other: Option<DocId>,
    pub other_left: bool,
    pub same_file: bool,
    pub outline: bool,
    pub library: bool,
}

/// What the left pane shows, one at a time.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PaneFace {
    Files,
    Functions,
    Notes,
}

impl PaneFace {
    pub const ALL: [PaneFace; 3] = [PaneFace::Files, PaneFace::Functions, PaneFace::Notes];

    pub fn name(self) -> &'static str {
        match self {
            PaneFace::Files => "Files",
            PaneFace::Functions => "Functions",
            PaneFace::Notes => "Notes",
        }
    }

    /// The name the session file keeps it by.
    pub fn key(self) -> &'static str {
        match self {
            PaneFace::Files => "files",
            PaneFace::Functions => "functions",
            PaneFace::Notes => "notes",
        }
    }

    pub fn from_key(key: &str) -> Option<PaneFace> {
        PaneFace::ALL.into_iter().find(|f| f.key() == key)
    }

    /// The head's switch for it.
    pub fn icon(self) -> &'static str {
        match self {
            PaneFace::Files => crate::chrome::glyph::FOLDER,
            PaneFace::Functions => crate::chrome::glyph::FUNCTIONS,
            PaneFace::Notes => crate::chrome::glyph::BOOKMARK,
        }
    }
}

/// The command bar's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum BarItem {
    /// A new untitled document, as Ctrl+N (issue #8).
    New,
    Open,
    /// The document in front saved, as Ctrl+S; greyed while it has nothing to save.
    Save,
    Reload,
    Recent,
    Files,
    /// The notes library in the left pane; lit while that is what the pane shows.
    Library,
    /// The preview in the mode the preferences name (issue #7); lit while the document is
    /// previewed that way.
    Preview,
    /// The arrow beside it: the menu of the three modes, and which one the button opens.
    PreviewMenu,
    /// The AI menu, under the button; there while the AI is on.
    AiEdit,
    FindPrev,
    FindNext,
    Theme,
    More,
}

/// The screen areas that are redrawn independently.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Region {
    Title,
    Bar,
    Files,
    Text,
    Status,
    /// The results panel under the text.
    Results,
    /// The second text pane of a split view.
    Other,
    /// The minimap, at the right edge of the text area.
    Minimap,
    /// The second pane's minimap.
    MinimapOther,
    /// The preview pane, beside the text.
    Preview,
}

pub const REGIONS: [Region; 10] = [
    Region::Title,
    Region::Bar,
    Region::Files,
    Region::Text,
    Region::Status,
    Region::Results,
    Region::Other,
    Region::Minimap,
    Region::MinimapOther,
    Region::Preview,
];

/// A text pane of a split view is at least this wide; a narrower window shows one pane.
pub const SPLIT_MIN: f32 = 260.0;

/// The second pane's text inside its region: all but the line that parts it from the first,
/// which the region draws itself. At the left of the first pane, with a minimap at the pane's
/// right edge (`minimap`), the minimap draws that line and the text keeps the whole region.
pub fn split_inner(rect: Rect, other_left: bool, px: f32, minimap: bool) -> Rect {
    if other_left && minimap {
        return rect;
    }
    let x = if other_left { rect.x } else { rect.x + px };
    Rect::new(x, rect.y, (rect.w - px).max(0.0), rect.h)
}

impl Region {
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Something the pointer can be over.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Hit {
    /// Tooltip key only: the modal task window owns the segment's actual hit.
    TaskSegment(crate::task_ui::TaskKind),
    Tab(usize),
    TabClose(usize),
    NewTab,
    TitleDrag,
    WinMin,
    WinMax,
    WinClose,
    Bar(BarItem),
    Find,
    FindClear,
    /// The replace strip: its text box, its buttons and the search options.
    Replace,
    ReplaceOne,
    ReplaceAll,
    ReplaceClose,
    /// The replace strip's "only in the selection" toggle.
    InSelection,
    FindOpt(FindOpt),
    /// The update bar's button and its close button.
    UpdateGo,
    /// The update bar's Restart button, once the new version is installed.
    UpdateRestart,
    UpdateClose,
    /// The crash bar's buttons.
    CrashOpen,
    CrashCopy,
    CrashClose,
    /// The bar that offers to close the tabs not opened for a week of use.
    StaleClose,
    StaleKeep,
    StaleDismiss,
    /// The rename bar's buttons (a file the AI made Markdown, offered a `.md` name).
    RenameGo,
    RenameKeep,
    RenameDismiss,
    /// The AI bar's button and its close button.
    AiBarGo,
    AiBarClose,
    /// The format bar's buttons, and its button for the Markdown menu when they do not all fit.
    Format(crate::commands::CommandId),
    FormatMore,
    /// The status strip's line-ending and encoding fields: each opens a menu.
    StatusEol,
    StatusEncoding,
    /// The indentation field: a tooltip only.
    StatusIndent,
    /// The notice that a big changed document has no crash copy: a tooltip only.
    StatusNoCopy,
    /// The language field: opens the language list above it.
    StatusLanguage,
    /// The results panel: a row of its list and its close button.
    ResultsRow(usize),
    ResultsClose,
    /// The panel's top edge: drag to change its height.
    ResultsEdge,
    /// The panel's replacement box and its buttons (replace in files).
    ResultsReplace,
    ResultsFolder,
    ResultsKinds,
    ResultsReplaceAll,
    ResultsUndo,
    /// "Undo this run" on the report of a plan's write.
    ResultsUndoRun,
    /// "File its parts from this note…" on the report of Write them up.
    ResultsNext,
    ResultsCancel,
    /// A row of the function list in the left pane.
    OutlineRow(usize),
    /// A row of the notes library in the left pane, and the button of its head that adds the
    /// open document.
    LibraryRow(usize),
    /// The box a name is typed in, over a row of the notes library.
    LibraryField,
    LibraryAdd,
    /// The Notes head's sort button: the menu of the library's sorts.
    LibrarySort,
    /// The two buttons of the pane's empty library: a new group, and the open file.
    LibraryNewGroup,
    LibraryAddOpen,
    /// The Notes pane's "Plan ready" row: the plan Escape kept comes back, or is dropped.
    LibraryPlanShow,
    LibraryPlanDrop,
    /// The head's switches: what the left pane shows.
    PaneFace(PaneFace),
    FilesRow(usize),
    FilesFolder,
    FilesOpenFolder,
    Splitter,
    ScrollBar(Scroller),
    /// The text area, the gutter included.
    Text,
    /// A gutter row: a press acts as on the text; the pointer over it shows the fold chevrons.
    Gutter,
    /// The fold chevron's cell of a line that starts a block, or is folded.
    Fold(usize),
    /// The box after a folded line: a press opens that fold.
    FoldBox(usize),
    /// The bookmark cell at the left end of a line's gutter: a press sets or removes the
    /// bookmark of that line.
    Bookmark(usize),
    /// The arrow at the first row of a difference in a comparison: copies that change to the
    /// document of the other pane. `other` is the second pane's arrow (it copies into the pane
    /// that has the keyboard); `hunk` is the block's index in the diff.
    CopyChange {
        other: bool,
        hunk: usize,
    },
    /// The line that parts the two panes of a split view: drag to resize, double click to halve.
    Divider,
    EmptyOpen,
    /// "New file" beside "Open file…" (issue #8).
    EmptyNew,
    EmptyRecent(usize),
    DlgButton(usize),
    DlgOpen(usize),
    DlgRemove(usize),
    DlgCard,
    /// "AI runs…": the buttons of the selected run.
    DlgRunShow,
    DlgRunUndo,
    DlgRunFinish,
    /// "Open the Recycle Bin" on the undo question of a run whose original is in it (5.4).
    DlgOpenBin,
    Backdrop,
    /// The second text pane of a split view: a click gives it the keyboard.
    Other,
    /// The minimap, and the second pane's.
    Minimap,
    MinimapOther,
}

/// A one-line box of the bar that takes Ctrl+Z and Ctrl+Y itself: they undo its own text, not the
/// document's.
pub fn undoable_field() -> TextField {
    let mut f = TextField::new();
    f.set_undo(true);
    f
}

impl Hit {
    /// The region whose look depends on this hit being hovered or pressed.
    pub fn region(self) -> Option<Region> {
        Some(match self {
            Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab | Hit::TitleDrag => Region::Title,
            Hit::WinMin | Hit::WinMax | Hit::WinClose => Region::Title,
            Hit::Bar(_)
            | Hit::Find
            | Hit::FindClear
            | Hit::UpdateGo
            | Hit::UpdateRestart
            | Hit::UpdateClose
            | Hit::CrashOpen
            | Hit::CrashCopy
            | Hit::CrashClose
            | Hit::StaleClose
            | Hit::StaleKeep
            | Hit::StaleDismiss
            | Hit::RenameGo
            | Hit::RenameKeep
            | Hit::RenameDismiss
            | Hit::AiBarGo
            | Hit::AiBarClose
            | Hit::Format(_)
            | Hit::FormatMore => Region::Bar,
            Hit::Replace
            | Hit::ReplaceOne
            | Hit::ReplaceAll
            | Hit::ReplaceClose
            | Hit::InSelection
            | Hit::FindOpt(_) => Region::Bar,
            Hit::StatusEol
            | Hit::StatusEncoding
            | Hit::StatusIndent
            | Hit::StatusNoCopy
            | Hit::StatusLanguage => Region::Status,
            Hit::ResultsRow(_)
            | Hit::ResultsClose
            | Hit::ResultsReplace
            | Hit::ResultsFolder
            | Hit::ResultsKinds
            | Hit::ResultsReplaceAll
            | Hit::ResultsUndo
            | Hit::ResultsUndoRun
            | Hit::ResultsNext
            | Hit::ResultsCancel
            | Hit::ScrollBar(Scroller::Results) => Region::Results,
            Hit::FilesRow(_)
            | Hit::OutlineRow(_)
            | Hit::LibraryRow(_)
            | Hit::LibraryField
            | Hit::LibraryAdd
            | Hit::LibrarySort
            | Hit::LibraryNewGroup
            | Hit::LibraryAddOpen
            | Hit::LibraryPlanShow
            | Hit::LibraryPlanDrop
            | Hit::PaneFace(_)
            | Hit::FilesFolder
            | Hit::FilesOpenFolder
            | Hit::Splitter
            | Hit::ScrollBar(Scroller::Files) => Region::Files,
            Hit::ScrollBar(Scroller::OtherText | Scroller::OtherTextH) => Region::Other,
            Hit::ScrollBar(Scroller::Page) => Region::Preview,
            Hit::CopyChange { other: true, .. } => Region::Other,
            Hit::ScrollBar(Scroller::Text | Scroller::TextH)
            | Hit::Text
            | Hit::Gutter
            | Hit::Fold(_)
            | Hit::FoldBox(_)
            | Hit::Bookmark(_)
            | Hit::CopyChange { .. }
            | Hit::EmptyOpen
            | Hit::EmptyNew
            | Hit::EmptyRecent(_) => Region::Text,
            Hit::Other => Region::Other,
            Hit::Minimap => Region::Minimap,
            Hit::MinimapOther => Region::MinimapOther,
            _ => return None,
        })
    }

    /// Hits that act on release over the same hit, and show a pressed state meanwhile.
    pub fn is_button(self) -> bool {
        !matches!(
            self,
            Hit::TitleDrag
                | Hit::Text
                | Hit::Gutter
                | Hit::Fold(_)
                | Hit::FoldBox(_)
                | Hit::Bookmark(_)
                | Hit::CopyChange { .. }
                | Hit::Other
                | Hit::Divider
                | Hit::ResultsEdge
                | Hit::Minimap
                | Hit::MinimapOther
                | Hit::Splitter
                | Hit::ScrollBar(_)
                | Hit::Find
                | Hit::Replace
                | Hit::ResultsReplace
                | Hit::ResultsFolder
                | Hit::ResultsKinds
                | Hit::LibraryField
                | Hit::Tab(_)
                | Hit::DlgCard
        )
    }
}

/// What a popup menu item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Cmd(CommandId),
    /// A tab context menu command for this tab.
    TabCmd(CommandId, usize),
    Recent(PathBuf),
    /// Open the Recent menu beside the open one.
    RecentMenu,
    /// Open the View menu beside the open one.
    ViewMenu,
    /// Open the Macro menu beside the open one.
    MacroMenu,
    /// Open the notes library's menu beside the open one.
    LibraryMenu,
    /// What a notes library pane menu does to row `n` (the empty-space menu's items ignore it).
    Library(LibAct, usize),
    /// The library is shown in this sort from now on, and its folder keeps it.
    LibrarySort(mdshared_app::library::order::Sort),
    /// Open the text menu's Lines, Convert, Markdown and Table submenus beside it.
    LinesMenu,
    ConvertMenu,
    MarkdownMenu,
    TableMenu,
    /// Open the text menu's AI submenu.
    AiMenu,
    /// Rewrite with saved AI prompt `n`.
    AiPrompt(usize),
    /// Saved AI prompt `n` into the instruction panel, to be changed (the item's Edit).
    AiEditPrompt(usize),
    /// Play saved macro `n` of the Macro menu.
    PlaySaved(usize),
    /// Make every line break of the document this one ("\r\n", "\n" or "\r").
    Eol(&'static str),
    /// Save the document in this encoding from now on.
    SaveIn(Encoding),
    /// Read the file again as this encoding, or as its bytes suggest.
    ReadAs(Option<Encoding>),
    Theme(ThemeChoice),
    /// The mode the Preview button opens, kept in the preferences.
    PreviewDefault(mdedit_core::prefs::PreviewMode),
    /// An editing command for the focused box of the bar.
    Edit(EditAct),
    /// Turns a search option on or off.
    Opt(FindOpt),
    /// Row `n` of the completion list.
    Complete(usize),
}

/// The items of the notes library pane's menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibAct {
    Open,
    OpenOther,
    /// Rename the group, section or note the row is, in a box over it.
    Rename,
    /// Rename the library file of a group.
    RenameFile,
    /// Point a group at a folder of the owner's, or clear that folder again.
    SetHome,
    ClearHome,
    /// "Move the notes…": the group's notes into its folder, or to match its headings.
    MoveNotes,
    /// "Markdown note from a file…": a text file's answer becomes a new note in this group (5.8).
    MarkdownNote,
    NewNote,
    NewSection,
    NewGroup,
    /// Write the open file under the row's group or section.
    AddOpen,
    MoveTo,
    FindFile,
    CopyPath,
    Reveal,
    GoToLine,
    EditFile,
    Remove,
    /// Delete the library file of a group, after asking.
    DeleteFile,
    /// "AI task on this note / these N notes…": the task window on the notes under the row.
    AiTask,
    RevealFolder,
    Refresh,
}

impl Act {
    /// The submenu this item opens, for the items that have one.
    pub fn submenu(&self) -> Option<PopupKind> {
        match self {
            Act::RecentMenu => Some(PopupKind::Recent),
            Act::ViewMenu => Some(PopupKind::View),
            Act::MacroMenu => Some(PopupKind::Macro),
            Act::LibraryMenu => Some(PopupKind::Library),
            Act::LinesMenu => Some(PopupKind::Lines),
            Act::ConvertMenu => Some(PopupKind::Convert),
            Act::MarkdownMenu => Some(PopupKind::Markdown),
            Act::TableMenu => Some(PopupKind::Table),
            Act::AiMenu => Some(PopupKind::Ai),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditAct {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PopupKind {
    Main,
    Recent,
    /// What shows and how: the Files pane, whitespace, zoom.
    View,
    /// Record and play.
    Macro,
    /// The notes library: the list, adding this file, and the library files.
    Library,
    /// The right-click menu of row `n` of the notes library in the left pane, and of the pane's
    /// empty space (also the Notes head's plus button).
    LibraryRow(usize),
    LibraryEmpty,
    /// The Notes head's sort menu.
    LibrarySort,
    /// The status strip's menus.
    Eol,
    Encoding,
    Tab(usize),
    /// The text area's right-click menu.
    Text,
    /// Its submenus: line commands, conversions, Markdown formatting, pipe tables.
    Lines,
    Convert,
    Markdown,
    Table,
    /// AI rewriting: the built-in requests and the saved prompts.
    Ai,
    /// The Preview button's arrow: the modes, each opened once, and the button's own.
    Preview,
    /// The find box's editing menu.
    Find,
    /// The word completion list at the caret; typing goes on in the text.
    Complete,
}

pub struct Popup {
    pub kind: PopupKind,
    body: PopupBody,
    /// Whether the access-key underlines show (the menu was opened by keyboard, or a key has
    /// been used in it since). The shared menu cannot be asked, so it is kept here.
    pub cues: bool,
    /// The Notes pane's row the keyboard was on when the click that opened this menu took the
    /// keyboard away: "AI task…" chosen here works on it. It goes with the menu, however the
    /// menu closes (Fable's second review of C1).
    pub library_row: Option<crate::library_pane::RowId>,
    /// This popup's own number, new for every popup made: what names its fade as it opens.
    pub serial: u64,
    sub_serial: u64,
    /// What the root menu had drawn where the submenu's blur reads, when the submenu last took
    /// its frosted copy ([`Popup::glass_over`]).
    sub_over: u64,
    /// The bar button the menu hangs from as its tab, when it was placed flush under it and
    /// across it (`menu::joins`); set by each frame's layout.
    pub tab: Option<crate::chrome::BarTab>,
    /// The document a text or tab menu was opened for (`App::show_popup`): the menu closes
    /// when that document stops being the one it acts on (the review of #49, F1).
    pub doc: Option<DocId>,
}

enum PopupBody {
    Single(Menu<Act>),
    Cascade(Cascade<Act>),
}

const SUBMENU_DWELL: std::time::Duration = std::time::Duration::from_millis(300);

thread_local! {
    /// Whether the system asks for high contrast, as last read (`set_high_contrast`): the menus
    /// are then opaque, whatever [`frosted`] says. The window's thread makes every menu.
    static HIGH_CONTRAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Says whether the system asks for high contrast; read each time the window gains the
/// keyboard. A menu opened after it is frosted or not by it.
pub fn set_high_contrast(on: bool) {
    HIGH_CONTRAST.set(on);
}

/// Whether the system asked for high contrast when it was last read.
pub fn high_contrast() -> bool {
    HIGH_CONTRAST.get()
}

/// Whether the popups of this kind are frosted (`menu::Glass`): every menu but the word
/// completion list, which opens again on each letter typed and would take a new blur each time.
pub fn frosted(kind: PopupKind) -> bool {
    kind != PopupKind::Complete
}

/// The look of a popup of this kind: the shared menu's own, frosted where [`frosted`] says so
/// and high contrast is off.
pub fn popup_look(kind: PopupKind, mut look: mdshared_ui::menu::Look) -> mdshared_ui::menu::Look {
    let on = frosted(kind) && !HIGH_CONTRAST.get();
    look.glass = on.then_some(mdshared_ui::menu::Glass::DEFAULT.with_pointer_hover_fill_only());
    look
}

pub(crate) fn overlay_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Popup {
    /// A popup whose access-key underlines show when `cues` (it was opened by keyboard).
    pub fn with_cues(kind: PopupKind, mut menu: Menu<Act>, cues: bool) -> Popup {
        menu.set_access_visible(cues);
        Popup {
            cues,
            ..Popup::new(kind, menu)
        }
    }

    /// Shows the underlines of this menu and of its submenu: a key was used in it.
    pub fn show_cues(&mut self) {
        self.cues = true;
        match &mut self.body {
            PopupBody::Single(m) => m.set_access_visible(true),
            PopupBody::Cascade(c) => c.set_access_visible(true),
        }
    }

    pub fn new(kind: PopupKind, mut menu: Menu<Act>) -> Popup {
        menu.set_look(popup_look(kind, menu.look()));
        Popup {
            kind,
            body: PopupBody::Single(menu),
            cues: true,
            library_row: None,
            serial: overlay_serial(),
            sub_serial: 0,
            sub_over: 0,
            tab: None,
            doc: None,
        }
    }

    /// [`cascade_marked`](Self::cascade_marked) of plain nodes, for the tests.
    #[cfg(test)]
    pub fn cascade(kind: PopupKind, root: Menu<Act>, nodes: Vec<Node<Act>>, cues: bool) -> Popup {
        let nodes = nodes
            .into_iter()
            .map(|n| {
                let opens = n.opens();
                (MarkedNode::from(n), opens)
            })
            .collect();
        Popup::cascade_marked(kind, root, nodes, cues)
    }

    /// Keep the root's own anchor (the More button is right aligned), but let shared place,
    /// open and close everything below it. Only menus with children take the cascade path.
    /// Each node's rows may be danger rows or headings (`MarkedItem`); each comes with whether
    /// it opens a submenu.
    pub fn cascade_marked(
        kind: PopupKind,
        mut root: Menu<Act>,
        nodes: Vec<(MarkedNode<Act>, bool)>,
        cues: bool,
    ) -> Popup {
        root.set_look(popup_look(kind, root.look()));
        let openers: Vec<_> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, (_, opens))| opens.then_some(i))
            .collect();
        let nodes = nodes.into_iter().map(|(n, _)| n).collect();
        let mut c = Cascade::new_marked(nodes, Rect::new(0.0, 0.0, 0.0, 0.0))
            .access_keys(true)
            .with_look(root.look())
            .with_delay(SUBMENU_DWELL)
            .keys_cancel_wait(true);
        *c.menu_mut(0).expect("a cascade has a root") = root.submenu_rows(openers);
        c.set_access_visible(cues);
        Popup {
            kind,
            body: PopupBody::Cascade(c),
            cues,
            library_row: None,
            serial: overlay_serial(),
            sub_serial: 0,
            sub_over: 0,
            tab: None,
            doc: None,
        }
    }

    pub fn root(&self) -> &Menu<Act> {
        match &self.body {
            PopupBody::Single(m) => m,
            PopupBody::Cascade(c) => c.menu(0).expect("a cascade has a root"),
        }
    }

    pub fn root_mut(&mut self) -> &mut Menu<Act> {
        match &mut self.body {
            PopupBody::Single(m) => m,
            PopupBody::Cascade(c) => c.menu_mut(0).expect("a cascade has a root"),
        }
    }

    pub fn sub_kind(&self) -> Option<PopupKind> {
        let PopupBody::Cascade(c) = &self.body else {
            return None;
        };
        c.path()
            .first()
            .and_then(|&i| self.root().items.get(i)?.id.submenu())
    }

    pub fn sub(&self) -> Option<&Menu<Act>> {
        let PopupBody::Cascade(c) = &self.body else {
            return None;
        };
        c.menu(1)
    }

    pub fn sub_mut(&mut self) -> Option<&mut Menu<Act>> {
        let PopupBody::Cascade(c) = &mut self.body else {
            return None;
        };
        c.menu_mut(1)
    }

    pub fn sub_serial(&self) -> Option<u64> {
        self.sub().map(|_| self.sub_serial)
    }

    pub fn place_in(&mut self, p: &mut Painter, room: Rect) {
        crate::overlays::fit_modify_room(self.root_mut(), p);
        if let Some(sub) = self.sub_mut() {
            crate::overlays::fit_modify_room(sub, p);
        }
        match &mut self.body {
            PopupBody::Single(m) => m.place_in(p, room),
            PopupBody::Cascade(c) => c.place_in(p, room),
        }
    }

    /// The menu under the point, the submenu first.
    pub fn menu_at(&self, x: f32, y: f32) -> Option<&Menu<Act>> {
        if let Some(s) = self.sub().filter(|s| s.contains(x, y)) {
            return Some(s);
        }
        self.root().contains(x, y).then(|| self.root())
    }

    /// Whether the point is on this menu or its submenu.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.menu_at(x, y).is_some()
    }

    pub fn pointer(&mut self, x: f32, y: f32, now: Instant) -> bool {
        self.changed(|body| match body {
            PopupBody::Single(m) => m.pointer(x, y),
            PopupBody::Cascade(c) => c.pointer(x, y, now),
        })
    }

    pub fn deadline(&self) -> Option<Instant> {
        match &self.body {
            PopupBody::Single(_) => None,
            PopupBody::Cascade(c) => c.deadline(),
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.changed(|body| match body {
            PopupBody::Single(_) => false,
            PopupBody::Cascade(c) => c.tick(now),
        })
    }

    pub fn click(&mut self, x: f32, y: f32) -> Outcome<Act> {
        self.changed(|body| match body {
            PopupBody::Single(m) => m.chosen().map_or(Outcome::Nothing, Outcome::Chosen),
            PopupBody::Cascade(c) => c.click(x, y),
        })
    }

    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let moved = match &mut self.body {
            PopupBody::Single(m) => m.contains(x, y) && m.scroll_by(dy),
            PopupBody::Cascade(c) => c.wheel(x, y, dy),
        };
        if moved {
            self.pointer(x, y, Instant::now());
        }
        moved
    }

    pub fn key(&mut self, key: &KeyName) -> Outcome<Act> {
        self.changed(|body| match body {
            PopupBody::Single(m) => match key {
                KeyName::Up | KeyName::Down | KeyName::Tab => {
                    m.step(*key != KeyName::Up);
                    Outcome::Changed
                }
                KeyName::Enter | KeyName::Space => {
                    m.chosen().map_or(Outcome::Nothing, Outcome::Chosen)
                }
                KeyName::Escape => Outcome::Close,
                KeyName::Char(c) => m.access_key(*c).map_or(Outcome::Ignored, Outcome::Chosen),
                _ => Outcome::Ignored,
            },
            PopupBody::Cascade(c) => {
                // Escape and Left must reach the builder's cancellation before a synthetic
                // Right can apply a pending pointer change. Other keys go to the open submenu.
                if matches!(key, KeyName::Escape | KeyName::Left) {
                    return c.key(key);
                }
                if matches!(key, KeyName::Home | KeyName::End) {
                    return Outcome::Ignored;
                }
                if c.depth() > 1 && c.focus() == 0 && c.deadline().is_none() {
                    let lit = c.menu(1).is_some_and(|m| m.hover.is_some());
                    c.key(&KeyName::Right);
                    if !lit && let Some(m) = c.menu_mut(1) {
                        m.hover = None;
                    }
                }
                c.key(if *key == KeyName::Tab {
                    &KeyName::Down
                } else {
                    key
                })
            }
        })
    }

    pub fn open_sub(&mut self, kind: PopupKind, keys: bool) {
        if self.sub_kind() == Some(kind) {
            return;
        }
        let Some(i) = self
            .root()
            .items
            .iter()
            .position(|item| item.id.submenu() == Some(kind))
        else {
            return;
        };
        self.changed(|body| {
            if let PopupBody::Cascade(c) = body {
                c.cancel_wait();
                if c.depth() > 1 {
                    c.key(&KeyName::Left);
                }
                c.menu_mut(0).expect("a cascade has a root").hover = Some(i);
                c.key(&KeyName::Right);
                if !keys && let Some(m) = c.menu_mut(1) {
                    m.hover = None;
                }
            }
        });
    }

    /// What the joined tab touches: its rectangle and the menu's shadow round it.
    pub fn tab_bounds(&self) -> Option<Rect> {
        let tab = self.tab?.rect;
        let (menu, drawn) = (self.root().rect(), self.root().drawn_bounds());
        let (l, t) = ((menu.x - drawn.x).max(0.0), (menu.y - drawn.y).max(0.0));
        let (r, b) = (
            (drawn.right() - menu.right()).max(0.0),
            (drawn.bottom() - menu.bottom()).max(0.0),
        );
        Some(Rect::new(tab.x - l, tab.y - t, tab.w + l + r, tab.h + t + b).inset(-1.0))
    }

    /// What is drawn under the open menus was drawn anew (text typed or scrolled under them,
    /// the caret's blink, a resize): the frosted ones take a new blurred copy at their next draw.
    pub fn under_changed(&mut self) {
        match &mut self.body {
            PopupBody::Single(m) => m.under_changed(),
            PopupBody::Cascade(c) => c.under_changed(),
        }
    }

    /// Before the submenu is drawn and after the root is: a frosted submenu blurs what stands
    /// under it and near it, the root menu included, so it takes a new copy when what the root
    /// drew there changed (its lit row, its scroll, its own new copy). The root and its
    /// submenu are drawn one by one here (`motion::draw_popup`), not by the cascade, which
    /// would watch this itself. Read from the frame, as the toolkit's cascade reads it: the
    /// root's rectangle where the submenu's blur reaches.
    pub fn glass_over(&mut self, p: &Painter) {
        use std::hash::{Hash, Hasher};
        let root = self.root().rect();
        let taken = self.root().glass_taken();
        let Some(sub) = self.sub() else {
            return;
        };
        let Some(glass) = sub.glass() else {
            return;
        };
        let reach = 3.0 * glass.radius + mdshared_ui::menu::KEPT + 1.0;
        let near = sub.rect().inset(-reach);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        taken.hash(&mut h);
        let (x0, y0) = (root.x.max(near.x), root.y.max(near.y));
        let (x1, y1) = (
            root.right().min(near.right()),
            root.bottom().min(near.bottom()),
        );
        if x1 > x0 && y1 > y0 {
            let (dx0, dy0, dx1, dy1) = p.dev_rect(Rect::new(x0, y0, x1 - x0, y1 - y0));
            let (w, ht) = (p.bmp.width as i32, p.bmp.height as i32);
            let (dx0, dx1) = (dx0.clamp(0, w) as usize, dx1.clamp(0, w) as usize);
            let (dy0, dy1) = (dy0.clamp(0, ht) as usize, dy1.clamp(0, ht) as usize);
            let stride = p.bmp.width as usize * 4;
            for y in dy0..dy1 {
                if let Some(row) = p.bmp.pixels.get(y * stride + dx0 * 4..y * stride + dx1 * 4) {
                    row.hash(&mut h);
                }
            }
        }
        let seen = h.finish();
        if seen != self.sub_over {
            self.sub_over = seen;
            if let Some(sub) = self.sub_mut() {
                sub.under_changed();
            }
        }
    }

    fn changed<R>(&mut self, f: impl FnOnce(&mut PopupBody) -> R) -> R {
        let before = self.sub_kind();
        let out = f(&mut self.body);
        if self.sub_kind().is_some_and(|k| Some(k) != before) {
            self.sub_serial = overlay_serial();
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DialogKind {
    About,
    Shortcuts,
    Recent,
    /// The saved macros: play or delete one, or all.
    Macros,
    /// A tab with unsaved changes is about to close: Save, Don't save, Cancel.
    Unsaved,
    /// A save found the file changed on disk: Overwrite, Cancel.
    Overwrite,
    /// A reload would drop unsaved changes: Reload, Cancel.
    Discard,
    /// Replace in files: the files to change, ticked, before anything is written.
    ReplaceFiles,
    /// A section of the notes library is about to be taken out, with the links under it.
    LibraryRemove,
    /// A library file is about to be deleted; the notes it lists stay where they are.
    LibraryDelete,
    /// "AI runs…": the records of the runs that wrote notes.
    Runs,
    /// The question before undoing one of them.
    RunUndo,
}

impl DialogKind {
    /// A question whose answer something waits for (`Ui::pending`, or for the library's own,
    /// `LibraryPane::removing`).
    pub fn is_confirm(self) -> bool {
        matches!(
            self,
            DialogKind::Unsaved
                | DialogKind::Overwrite
                | DialogKind::Discard
                | DialogKind::LibraryRemove
                | DialogKind::LibraryDelete
        )
    }
}

/// What goes on once the unsaved changes in its way are saved or given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    CloseTab(DocId),
    CloseOthers(DocId),
    CloseAll,
    Exit,
    /// Exit, then start the version the update installed (see `mdshared_app::relaunch`).
    Restart,
    Reload(DocId),
    /// Read the file again as this encoding, or as its bytes suggest.
    ReadAs(DocId, Option<Encoding>),
}

/// The question on screen: the document it is about and what waits for the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub doc: DocId,
    pub after: After,
}

pub struct Dialog {
    pub kind: DialogKind,
    pub serial: u64,
    pub drawn: bool,
    pub presented: bool,
    /// Scroll of a long list, logical px.
    pub scroll: f32,
    /// The scrollable list's height and its content's, set when drawn.
    pub view: f32,
    pub content: f32,
    pub list: Rect,
    /// The file a question is about.
    pub subject: String,
}

impl Dialog {
    pub fn new(kind: DialogKind) -> Dialog {
        Dialog {
            kind,
            serial: overlay_serial(),
            drawn: false,
            presented: false,
            scroll: 0.0,
            view: 0.0,
            content: 0.0,
            list: Rect::default(),
            subject: String::new(),
        }
    }
}

/// How a text selection drag grows: by characters, words (after a double click) or lines (after
/// a triple click), from the unit first pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectUnit {
    Grapheme,
    Word,
    Line,
}

/// A press being held: what it started on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    /// A selection on the preview pane's page, the button down.
    Preview,
    /// A tab pressed; it becomes a reorder once the pointer moves a few px.
    Tab {
        index: usize,
        x: f32,
        moving: bool,
    },
    /// A note of the notes library pressed; it becomes a move once the pointer moves a few px,
    /// and drops on a group or a section of the pane (`library_drag`). `Esc` abandons it.
    LibraryNote {
        row: usize,
        x: f32,
        y: f32,
        moving: bool,
    },
    Splitter {
        x: f32,
        width: f32,
    },
    /// The divider of a split view, dragged.
    Divider,
    /// The results panel's top edge, dragged: the pointer's y and the height at the press.
    ResultsEdge {
        y: f32,
        h: f32,
    },
    /// The title row pressed: the window moves once the pointer has gone a few px, so that a
    /// press and release without moving can still be half of a double click.
    Title {
        x: f32,
        y: f32,
    },
    /// A press on a scroll bar of the main window, until its release (`app/bars.rs`).
    Thumb {
        target: Scroller,
    },
    /// Selecting text: the unit and the range first pressed.
    Select {
        unit: SelectUnit,
        origin: (usize, usize),
    },
    /// A column selection dragged out with Alt held: the line and display column pressed.
    Column {
        line: usize,
        col: usize,
    },
    /// Selecting in the focused box of the bar.
    FindSelect,
    /// The band of the minimap of document `doc`'s view `slot`, held `grab` device px below its
    /// top.
    Minimap {
        grab: f32,
        doc: mdedit_highlight::DocId,
        slot: u8,
    },
}

pub struct Panes {
    pub files: bool,
    pub files_w: f32,
    pub files_scroll: f32,
    /// Content and view heights, set when drawn, for wheel clamping.
    pub files_content: f32,
    pub files_view: f32,
}

impl Panes {
    /// Scrolls the Files pane by `dy`, clamped. True if it moved.
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let next = (self.files_scroll + dy)
            .clamp(0.0, (self.files_content - self.files_view).max(0.0))
            .round();
        let moved = next != self.files_scroll;
        self.files_scroll = next;
        moved
    }
}

/// Keep the Files pane view separate from its disk read. The pinned tree
/// provides sorted, filtered directory rows but cannot cross threads.
#[derive(Default)]
pub struct FilesTree {
    root: Option<PathBuf>,
    expanded: std::collections::HashSet<PathBuf>,
    rows: Vec<FileRow>,
    revision: u64,
}

pub(crate) struct FilesScan {
    root: PathBuf,
    expanded: std::collections::HashSet<PathBuf>,
    revision: u64,
}

pub(crate) struct FilesRead {
    rows: Vec<FileRow>,
    expanded: std::collections::HashSet<PathBuf>,
    revision: u64,
}

fn files_path_key(path: &Path) -> std::ffi::OsString {
    files_path_key_for(path, mdshared_app::paths::NAMES_IGNORE_CASE)
}

fn files_path_key_for(path: &Path, folded: bool) -> std::ffi::OsString {
    if !folded {
        return path.as_os_str().to_owned();
    }
    let raw = path.to_string_lossy();
    let mut key = mdshared_app::paths::strip_verbatim(&raw).unwrap_or_else(|| raw.into_owned());
    if cfg!(windows) {
        key = key.replace('/', "\\");
    }
    key.to_lowercase().into()
}

impl FilesScan {
    pub(crate) fn read(self, stop: &std::sync::atomic::AtomicBool) -> FilesRead {
        fn collect(
            dir: &Path,
            expanded: &mut std::collections::HashMap<
                std::ffi::OsString,
                std::collections::HashSet<PathBuf>,
            >,
            depth: u16,
            out: &mut Vec<FileRow>,
            stop: &std::sync::atomic::AtomicBool,
        ) {
            if depth > 32 || out.len() >= 4000 || crate::app::disk_scan::cancelled(stop).is_err() {
                return;
            }
            let mut single = FileTree::new(Rules {
                shows_file: Box::new(|_| true),
            });
            single.set_root(Some(dir.to_path_buf()));
            let mut seen = std::collections::HashSet::new();
            let mut ambiguous = std::collections::HashSet::new();
            if mdshared_app::paths::NAMES_IGNORE_CASE && !expanded.is_empty() {
                for row in single.rows().iter().filter(|row| row.is_dir) {
                    let key = files_path_key(&row.path);
                    if expanded.contains_key(&key) && !seen.insert(key.clone()) {
                        ambiguous.insert(key);
                    }
                }
            }
            for row in single.rows() {
                if out.len() >= 4000 || crate::app::disk_scan::cancelled(stop).is_err() {
                    break;
                }
                let mut row = row.clone();
                row.depth = depth;
                if row.is_dir && !expanded.is_empty() {
                    let key = files_path_key(&row.path);
                    if let Some(open) = expanded.get_mut(&key) {
                        if open.contains(&row.path) {
                            row.expanded = true;
                        } else if !ambiguous.contains(&key) {
                            open.clear();
                            open.insert(row.path.clone());
                            row.expanded = true;
                        }
                    }
                }
                let child = row.expanded.then(|| row.path.clone());
                out.push(row);
                if let Some(child) = child {
                    collect(&child, expanded, depth + 1, out, stop);
                }
            }
        }
        let mut rows = Vec::new();
        let mut expanded = std::collections::HashMap::<_, std::collections::HashSet<_>>::new();
        for path in self.expanded {
            expanded
                .entry(files_path_key(&path))
                .or_default()
                .insert(path);
        }
        collect(&self.root, &mut expanded, 0, &mut rows, stop);
        FilesRead {
            rows,
            expanded: expanded.into_values().flatten().collect(),
            revision: self.revision,
        }
    }
}

impl FilesTree {
    pub fn set_root(&mut self, root: Option<PathBuf>) {
        self.root = root;
        self.expanded.clear();
        self.rows.clear();
        self.refresh();
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn rows(&self) -> &[FileRow] {
        &self.rows
    }

    pub fn toggle(&mut self, index: usize) -> bool {
        let Some(row) = self.rows.get(index).filter(|row| row.is_dir) else {
            return false;
        };
        if !self.expanded.remove(&row.path) {
            self.expanded.insert(row.path.clone());
        }
        self.refresh()
    }

    pub fn refresh(&mut self) -> bool {
        self.scan().is_some_and(|scan| {
            self.install(scan.read(&std::sync::atomic::AtomicBool::new(false))) == Some(true)
        })
    }

    pub(crate) fn visible(&self, path: &Path) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.path == path)
            .or_else(|| {
                self.rows
                    .iter()
                    .position(|row| mdshared_app::paths::same_path(&row.path, path))
            })
    }

    /// Opens the ancestors of a file under this root for the next listing.
    pub(crate) fn expand_towards(&mut self, path: &Path) -> bool {
        let Some(root) = self.root() else {
            return false;
        };
        let mut parents = Vec::new();
        for parent in path.ancestors().skip(1) {
            if mdshared_app::paths::same_path(root, parent) {
                let before = self.expanded.len();
                for parent in parents {
                    if let Some(i) = self.visible(parent) {
                        self.expanded.insert(self.rows[i].path.clone());
                    } else {
                        let key = files_path_key(parent);
                        if !self.expanded.iter().any(|p| files_path_key(p) == key) {
                            self.expanded.insert(parent.to_path_buf());
                        }
                    }
                }
                if self.expanded.len() != before {
                    self.revision = self.revision.wrapping_add(1);
                }
                return true;
            }
            parents.push(parent);
        }
        false
    }

    pub(crate) fn scan(&mut self) -> Option<FilesScan> {
        self.revision = self.revision.wrapping_add(1);
        Some(FilesScan {
            root: self.root.clone()?,
            expanded: self.expanded.clone(),
            revision: self.revision,
        })
    }

    /// A current listing can be accepted without changing any rows.
    pub(crate) fn install(&mut self, read: FilesRead) -> Option<bool> {
        if read.revision != self.revision {
            return None;
        }
        self.expanded = read.expanded;
        if read.rows == self.rows {
            return Some(false);
        }
        self.rows = read.rows;
        Some(true)
    }
}

/// "AI runs…": the records read when the dialog opened, the row chosen, and the undo question
/// that is in front of it.
#[derive(Default)]
pub struct RunsDialog {
    pub library: Option<PathBuf>,
    pub list: Vec<mdedit_core::runs::Run>,
    /// The record files of a later version, or that are no record, listed with nothing enabled.
    pub unread: Vec<mdedit_core::runs::Unread>,
    pub sel: usize,
    /// What the list says of the runs undo will not act on, by the run's record file
    /// (`run_standing`): read when the list is opened. A run with no entry is signed.
    pub marks: std::collections::HashMap<PathBuf, crate::run_standing::Mark>,
    /// The run whose undo is being asked about: its record, the question's sentence, and whether
    /// the undo can run at all (a refusal says what to put back first).
    pub undo: Option<(PathBuf, String, bool)>,
    /// The removals displayed in the current question, checked again at confirmation.
    pub asked: Option<UndoApproval>,
    /// An interrupted undo whose recovery the user is reviewing.
    pub recovery: Option<UndoRecoveryApproval>,
    pub move_review: Option<Box<crate::app::MoveUndoReview>>,
    /// The question's run put its original in the Recycle Bin and undo waits for it: the
    /// question offers "Open the Recycle Bin" (5.4), where the system can open it.
    pub bin: bool,
}

pub struct UndoRecoveryApproval {
    pub marker: PathBuf,
    pub token: Result<mdedit_core::runs::UndoIntentApproval, String>,
}

pub type RunRevision = (crate::docs::FileIdentity, mdedit_core::runs::RecordRevision);

pub struct UndoApproval {
    pub run: PathBuf,
    pub record: mdedit_core::runs::Record,
    pub plan: mdedit_core::runs::UndoPlan,
    pub permanent: Vec<PathBuf>,
    pub revision: Option<RunRevision>,
}

pub struct Ui {
    pub panes: Panes,
    pub pane_focus: mdshared_ui::focus::Focus<PaneFace>,
    pub pane_cursor: Option<usize>,
    /// What "Find in files" found, in the panel under the text.
    pub results: crate::results::Results,
    /// The function list, shown in the left pane in the Files tree's place.
    pub outline: crate::outline::Outline,
    pub library: crate::library_pane::LibraryPane,
    /// "AI runs…".
    pub runs: RunsDialog,
    pub tree: FilesTree,
    pub find: TextField,
    /// A box of the bar has the keyboard; `field` says which.
    pub find_focused: bool,
    pub field: BarField,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// The replacement text, and whether its strip shows.
    pub replace: TextField,
    pub replace_open: bool,
    /// What Go to line is typing.
    pub goto: TextField,
    /// The queries and replacements typed before, for Up and Down in the two boxes.
    pub find_recall: crate::recall::Recall,
    pub replace_recall: crate::recall::Recall,
    /// The Go to box is asking for a macro's name instead of a line.
    pub naming: bool,
    /// The settings dialog, while it is open.
    pub settings: Option<mdshared_ui::settings::pages::Form>,
    /// The settings page shown last this run: the dialog opens on it again.
    pub settings_page: usize,
    /// Counts what changed in the dialog, so the overlay is drawn again.
    pub overlay_tick: u64,
    pub caret_on: bool,
    /// When the caret next blinks.
    pub caret_due: Option<Instant>,
    /// Logical pointer position.
    pub mouse: (f32, f32),
    /// The last thing the user did was press a key, not a mouse button: a menu opened now shows
    /// its access-key underlines (the Windows convention). True before any input, so that the
    /// menus of a `--shot` show them.
    pub keyboard: bool,
    /// The preview pane's page has the keyboard and something selected: Copy acts on it.
    pub page_selected: bool,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub drag: Option<Drag>,
    /// The toolkit's pointer for the main window's scroll bars, and the bar a press is with.
    pub bars: mdshared_ui::scroll::BarPointer,
    pub bar_hold: Option<BarHold>,
    pub popup: Option<Popup>,
    pub dialog: Option<Dialog>,
    /// What the question dialog on screen is about.
    pub pending: Option<Pending>,
    /// The window's tooltip: which control's it is, when it shows, and what a press hides
    /// (shared's `Tooltip`, its delay counted from the pointer coming to rest).
    pub tip: mdshared_ui::tooltip::Tooltip<Hit>,
    /// What the tooltip was last pointed at, and where the pointer was: a move that changes
    /// neither takes no work at all (`App::update_tip`).
    pub tip_point: Option<(Option<Hit>, (f32, f32))>,
    /// Hover row in the Manage recent dialog.
    pub dlg_hover_row: Option<usize>,
    /// The last left press, for double and triple clicks: when, where, and the count.
    pub last_press: Option<(Instant, (f32, f32), u32)>,
    /// When the next auto-scroll step of a selection drag is due.
    pub autoscroll_due: Option<Instant>,
}

impl Ui {
    /// Takes the tooltip away, and forgets what it was pointed at: coming back to the same
    /// control at the same place arms it again as it would the first time (its delay from the
    /// rest, not "at once as a neighbour").
    pub fn hide_tip(&mut self) {
        self.tip.hide();
        self.tip_point = None;
    }

    /// What the left pane shows, or would show when it is opened.
    pub fn pane_face(&self) -> PaneFace {
        if self.outline.on {
            PaneFace::Functions
        } else if self.library.on {
            PaneFace::Notes
        } else {
            PaneFace::Files
        }
    }

    /// Sets what the left pane shows (and opens the pane); the flags the faces are kept in
    /// never disagree.
    pub fn set_pane_face(&mut self, face: PaneFace) {
        if face != self.pane_face() {
            self.pane_focus.blur();
            self.pane_cursor = None;
        }
        self.panes.files = true;
        self.outline.on = face == PaneFace::Functions;
        self.library.on = face == PaneFace::Notes;
        if face != PaneFace::Notes {
            self.drop_library_press();
            self.library.cursor = None;
            self.library.focused = false;
            self.library.stop_edit();
            self.drop_library_field_focus();
        }
    }

    /// The keyboard was in the pane's name box, which is gone: it goes back to the text.
    pub fn drop_library_field_focus(&mut self) {
        if self.field == BarField::Library {
            self.field = BarField::Find;
            self.find_focused = false;
        }
    }

    /// Lets go of a note or group pressed in the notes pane, whether it moved yet or not: the
    /// release that comes after acts on nothing (review of #53, F9). True when one was held.
    pub fn drop_library_press(&mut self) -> bool {
        let held = matches!(self.drag, Some(Drag::LibraryNote { .. }));
        if held {
            self.drag = None;
            self.autoscroll_due = None;
            self.library.let_go();
        }
        held
    }

    /// Shuts the left pane, whatever it shows.
    pub fn hide_pane(&mut self) {
        self.pane_focus.blur();
        self.pane_cursor = None;
        self.panes.files = false;
        self.outline.on = false;
        self.library.on = false;
        self.drop_library_press();
        self.library.cursor = None;
        self.library.focused = false;
        self.library.stop_edit();
        self.drop_library_field_focus();
    }

    pub fn new() -> Ui {
        Ui {
            pane_focus: mdshared_ui::focus::Focus::new(),
            pane_cursor: None,
            panes: Panes {
                files: false,
                files_w: PANE_DEFAULT,
                files_scroll: 0.0,
                files_content: 0.0,
                files_view: 0.0,
            },
            tree: FilesTree::default(),
            find: undoable_field(),
            find_focused: false,
            field: BarField::Find,
            match_case: false,
            whole_word: false,
            regex: false,
            results: Default::default(),
            outline: Default::default(),
            library: Default::default(),
            runs: RunsDialog::default(),
            replace: undoable_field(),
            replace_open: false,
            goto: undoable_field(),
            find_recall: crate::recall::Recall::default(),
            replace_recall: crate::recall::Recall::default(),
            naming: false,
            settings: None,
            settings_page: 0,
            overlay_tick: 0,
            caret_on: true,
            caret_due: None,
            mouse: (-1.0, -1.0),
            keyboard: true,
            page_selected: false,
            hover: None,
            pressed: None,
            drag: None,
            bars: mdshared_ui::scroll::BarPointer::new(),
            bar_hold: None,
            popup: None,
            dialog: None,
            pending: None,
            tip: mdshared_ui::tooltip::Tooltip::new(),
            tip_point: None,
            dlg_hover_row: None,
            last_press: None,
            autoscroll_due: None,
        }
    }

    /// The box of the bar the keyboard goes to when one is focused.
    pub fn field(&self) -> &TextField {
        match self.field {
            BarField::Find => &self.find,
            BarField::Replace => &self.replace,
            BarField::Goto => &self.goto,
            BarField::ResultsReplace => &self.results.replace.field,
            BarField::ResultsFolder => &self.results.folder,
            BarField::ResultsKinds => &self.results.kinds,
            BarField::Library => &self.library.field,
        }
    }

    /// Go to line is being typed: its box shows in the find box's place.
    pub fn going_to(&self) -> bool {
        self.find_focused && self.field == BarField::Goto
    }

    pub fn field_ref(&self) -> &TextField {
        match self.field {
            BarField::Find => &self.find,
            BarField::Replace => &self.replace,
            BarField::Goto => &self.goto,
            BarField::ResultsReplace => &self.results.replace.field,
            BarField::ResultsFolder => &self.results.folder,
            BarField::ResultsKinds => &self.results.kinds,
            BarField::Library => &self.library.field,
        }
    }

    /// The remembered texts of a box; the go-to box has none, and gets the replacements' list.
    pub fn recall(&self, field: BarField) -> &crate::recall::Recall {
        match field {
            BarField::Find => &self.find_recall,
            _ => &self.replace_recall,
        }
    }

    pub fn recall_mut(&mut self, field: BarField) -> &mut crate::recall::Recall {
        match field {
            BarField::Find => &mut self.find_recall,
            _ => &mut self.replace_recall,
        }
    }

    pub fn field_mut(&mut self) -> &mut TextField {
        match self.field {
            BarField::Find => &mut self.find,
            BarField::Replace => &mut self.replace,
            BarField::Goto => &mut self.goto,
            BarField::ResultsReplace => &mut self.results.replace.field,
            BarField::ResultsFolder => &mut self.results.folder,
            BarField::ResultsKinds => &mut self.results.kinds,
            BarField::Library => &mut self.library.field,
        }
    }

    /// Gives one of the bar's boxes the keyboard.
    pub fn focus_field(&mut self, field: BarField) {
        self.field = field;
        self.find_focused = true;
        self.results.set_focus(false);
    }

    /// Hides the replace strip; the keyboard goes back to the text if its box had it.
    pub fn close_replace(&mut self) {
        self.replace_open = false;
        if self.field == BarField::Replace {
            self.field = BarField::Find;
            self.find_focused = false;
        }
    }

    pub fn options(&self) -> FindOptions {
        FindOptions {
            match_case: self.match_case,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }

    pub fn option(&self, opt: FindOpt) -> bool {
        match opt {
            FindOpt::Case => self.match_case,
            FindOpt::Word => self.whole_word,
            FindOpt::Regex => self.regex,
        }
    }

    pub fn toggle_option(&mut self, opt: FindOpt) {
        let flag = match opt {
            FindOpt::Case => &mut self.match_case,
            FindOpt::Word => &mut self.whole_word,
            FindOpt::Regex => &mut self.regex,
        };
        *flag = !*flag;
    }

    pub fn popup_kind(&self) -> Option<PopupKind> {
        self.popup.as_ref().map(|p| p.kind)
    }
}

/// Where everything goes this frame, in logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Areas {
    pub w: f32,
    pub h: f32,
    pub title: Rect,
    pub bar: Rect,
    pub files: Option<Rect>,
    /// The text region: gutter, text and scrollbars, or the empty state.
    pub text: Rect,
    pub status: Rect,
    /// The results panel, under the text.
    pub results: Option<Rect>,
    /// The second text pane of a split view; `text` is the one with the keyboard.
    pub other: Option<Rect>,
    /// The minimap, at the right edge of what the `text` area was before it gave the column up.
    pub minimap: Option<Rect>,
    /// The second pane's minimap, at the right edge of that pane.
    pub minimap_other: Option<Rect>,
    /// The line between the panes of a split view.
    pub divider: Option<Divider>,
    /// The preview pane, at the right of the text (with the divider between them).
    pub preview: Option<Rect>,
}

/// Where a split view's panes part: the x of the line, and the span both panes share.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Divider {
    pub x: f32,
    pub left: f32,
    pub right: f32,
}

/// The pointer is this far (logical px) from the divider's line, either side, and it is hit.
pub const DIVIDER_GRAB: f32 = 3.0;

impl Divider {
    /// The strip the pointer can grab, over the text's height `y..y+h`.
    pub fn grab(&self, y: f32, h: f32) -> Rect {
        Rect::new(self.x - DIVIDER_GRAB, y, 2.0 * DIVIDER_GRAB, h)
    }

    /// The share of the span the left pane gets when the line is dragged to `x`, kept so both
    /// panes keep `SPLIT_MIN`.
    pub fn ratio_at(&self, x: f32) -> f32 {
        split_ratio(self.right - self.left, x - self.left)
    }
}

/// The left pane's share of a span `width` wide when it is `left` wide, clamped so both panes
/// keep `SPLIT_MIN`; a span too narrow for two panes gives one half.
pub fn split_ratio(width: f32, left: f32) -> f32 {
    if width < 2.0 * SPLIT_MIN || !left.is_finite() {
        return 0.5;
    }
    (left / width).clamp(SPLIT_MIN / width, 1.0 - SPLIT_MIN / width)
}

impl Areas {
    pub fn region(&self, r: Region) -> Option<Rect> {
        match r {
            Region::Title => Some(self.title),
            Region::Bar => Some(self.bar),
            Region::Files => self.files,
            Region::Text => Some(self.text),
            Region::Status => Some(self.status),
            Region::Results => self.results,
            Region::Other => self.other,
            Region::Minimap => self.minimap,
            Region::MinimapOther => self.minimap_other,
            Region::Preview => self.preview,
        }
    }

    /// Gives the right edge of each text pane to a minimap, when the pane keeps `TEXT_MIN`
    /// beside it (the second pane's rectangle includes the line that parts it from the first).
    pub fn with_minimap(self, on: bool) -> Areas {
        self.with_minimap_width(on, crate::live::minimap_width())
    }

    /// `with_minimap` for a column `width` logical px wide.
    pub fn with_minimap_width(mut self, on: bool, width: f32) -> Areas {
        use crate::minimap::TEXT_MIN;
        if !on {
            return self;
        }
        if self.text.w - width >= TEXT_MIN {
            let t = self.text;
            self.minimap = Some(Rect::new(t.right() - width, t.y, width, t.h));
            self.text.w -= width;
        }
        if let Some(o) = self.other
            && o.w - width >= TEXT_MIN
        {
            self.minimap_other = Some(Rect::new(o.right() - width, o.y, width, o.h));
            self.other = Some(Rect::new(o.x, o.y, o.w - width, o.h));
        }
        self
    }

    /// Gives half of the text to a second pane, at its left or its right, when both halves
    /// keep `SPLIT_MIN`.
    pub fn with_split(mut self, on: bool, other_left: bool, ratio: f32) -> Areas {
        if !on || self.text.w < 2.0 * SPLIT_MIN {
            return self;
        }
        let t = self.text;
        let half = (t.w * split_ratio(t.w, t.w * ratio)).floor();
        self.divider = Some(Divider {
            x: t.x + half,
            left: t.x,
            right: t.right(),
        });
        let (a, b) = (
            Rect::new(t.x, t.y, half, t.h),
            Rect::new(t.x + half, t.y, t.w - half, t.h),
        );
        (self.text, self.other) = if other_left {
            (b, Some(a))
        } else {
            (a, Some(b))
        };
        self
    }

    /// Gives the right of the text to the preview pane, the share `ratio` leaves, when there is
    /// no split view and both keep `SPLIT_MIN`.
    pub fn with_preview(mut self, on: bool, ratio: f32) -> Areas {
        if !on || self.other.is_some() || self.text.w < 2.0 * SPLIT_MIN {
            return self;
        }
        let t = self.text;
        let half = (t.w * split_ratio(t.w, t.w * ratio)).floor();
        self.divider = Some(Divider {
            x: t.x + half,
            left: t.x,
            right: t.right(),
        });
        self.text = Rect::new(t.x, t.y, half, t.h);
        self.preview = Some(Rect::new(t.x + half, t.y, t.w - half, t.h));
        self
    }

    /// Gives the bottom of the text to the results panel when it is open and the text keeps
    /// enough height.
    pub fn with_results(mut self, open: bool, want: f32) -> Areas {
        use crate::results::RESULTS_TEXT_MIN;
        let h = want.min(self.text.h - RESULTS_TEXT_MIN);
        if open && h >= 90.0 {
            self.text.h -= h;
            self.results = Some(Rect::new(self.text.x, self.text.bottom(), self.text.w, h));
        }
        self
    }

    /// Splits a `w` x `h` window. The status strip runs along the whole bottom; the Files pane
    /// shrinks, then hides, so the text keeps `PAGE_MIN`. `notice` is the height of a bar shown
    /// under the command bar (the update bar), which belongs to the bar's region.
    pub fn compute(w: f32, h: f32, files_on: bool, files_w: f32, notice: f32) -> Areas {
        let title = Rect::new(0.0, 0.0, w, TITLE_H);
        let bar = Rect::new(0.0, TITLE_H, w, BAR_H + notice);
        let top = TITLE_H + BAR_H + notice;
        let status_y = (h - STATUS_H).max(top);
        let status = Rect::new(0.0, status_y, w, (h - status_y).max(0.0));
        let body_h = (status_y - top).max(0.0);
        let mut fw = if files_on { files_w } else { 0.0 };
        if fw + PAGE_MIN > w && fw > 0.0 {
            fw = (w - PAGE_MIN).max(PANE_MIN);
        }
        if fw + PAGE_MIN > w {
            fw = 0.0;
        }
        let files = (fw > 0.0).then(|| Rect::new(0.0, top, fw, body_h));
        let text = Rect::new(fw, top, (w - fw).max(0.0), body_h);
        Areas {
            w,
            h,
            title,
            bar,
            files,
            text,
            status,
            results: None,
            other: None,
            minimap: None,
            minimap_other: None,
            divider: None,
            preview: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_minimap_takes_its_width_from_the_text_and_hides_when_that_leaves_too_little() {
        use crate::minimap::{TEXT_MIN, WIDTH};
        let a = Areas::compute(1280.0, 800.0, false, 250.0, 0.0);
        let m = a.with_minimap_width(true, WIDTH);
        let t = m.minimap.unwrap();
        assert_eq!(t.w, WIDTH);
        assert_eq!(m.text.w, a.text.w - WIDTH);
        // At the text's right edge, full height.
        assert_eq!((t.right(), t.y, t.h), (a.text.right(), a.text.y, a.text.h));
        assert_eq!(m.text.right(), t.x);
        assert_eq!(m.region(Region::Minimap), Some(t));
        // Off, nothing changes.
        assert_eq!(a.with_minimap_width(false, WIDTH), a);
        // Just enough room keeps it; one px less hides it.
        let w = TEXT_MIN + WIDTH;
        assert!(
            Areas::compute(w, 600.0, false, 250.0, 0.0)
                .with_minimap_width(true, WIDTH)
                .minimap
                .is_some()
        );
        assert!(
            Areas::compute(w - 1.0, 600.0, false, 250.0, 0.0)
                .with_minimap_width(true, WIDTH)
                .minimap
                .is_none()
        );
        // With the split each pane has its own, at its right edge.
        let plain = a.with_split(true, false, 0.5);
        let s = plain.with_minimap_width(true, WIDTH);
        assert_eq!(s.other.unwrap().w, plain.other.unwrap().w - WIDTH);
        assert_eq!(s.minimap.unwrap().right(), plain.text.right());
        let mo = s.minimap_other.unwrap();
        assert_eq!(mo.right(), plain.other.unwrap().right());
        assert_eq!(s.other.unwrap().right(), mo.x);
        assert_eq!(s.region(Region::MinimapOther), Some(mo));
        let lp = a.with_split(true, true, 0.5);
        let l = lp.with_minimap_width(true, WIDTH);
        assert_eq!(l.minimap.unwrap().right(), lp.text.right());
        assert_eq!(l.minimap_other.unwrap().right(), lp.other.unwrap().right());
        // A pane too narrow for the column and the text goes without it.
        let narrow = Areas::compute(900.0, 600.0, false, 250.0, 0.0).with_split(true, false, 0.5);
        assert_eq!(narrow.text.w, 450.0);
        assert!(narrow.with_minimap_width(true, WIDTH).minimap.is_some());
        let narrow = Areas::compute(800.0, 600.0, false, 250.0, 0.0).with_split(true, false, 0.5);
        assert!(narrow.with_minimap_width(true, WIDTH).minimap.is_none());
        // The results panel takes the text's height first and the column follows.
        let r = a
            .with_results(true, crate::results::RESULTS_H)
            .with_minimap_width(true, WIDTH);
        assert_eq!(r.minimap.unwrap().h, r.text.h);
        // A wider or narrower column (the setting) takes that much, in both panes, and the text
        // keeps what the same rule leaves it.
        for width in [48.0, 150.0, 240.0] {
            let m = a.with_minimap_width(true, width);
            assert_eq!(m.minimap.unwrap().w, width);
            assert_eq!(m.text.w, a.text.w - width);
            let s = plain.with_minimap_width(true, width);
            assert_eq!(s.minimap_other.unwrap().w, width);
            assert_eq!(s.other.unwrap().w, plain.other.unwrap().w - width);
        }
        let w = TEXT_MIN + 200.0;
        let one = |width| {
            Areas::compute(w, 600.0, false, 250.0, 0.0)
                .with_minimap_width(true, width)
                .minimap
        };
        assert!(one(200.0).is_some() && one(201.0).is_none());
    }

    #[test]
    fn the_divider_follows_the_share_and_keeps_both_panes_wide_enough() {
        let a = Areas::compute(1280.0, 800.0, false, 250.0, 0.0);
        // Halves, as before.
        let half = a.with_split(true, false, 0.5);
        assert_eq!(half.text.w, 640.0);
        assert_eq!(half.divider.unwrap().x, 640.0);
        // A share moves the line; the second pane has the rest, whichever side it is on.
        let s = a.with_split(true, false, 0.25);
        assert_eq!((s.text.w, s.other.unwrap().w), (320.0, 960.0));
        assert_eq!(s.divider.unwrap().x, 320.0);
        let l = a.with_split(true, true, 0.25);
        assert_eq!((l.other.unwrap().w, l.text.w), (320.0, 960.0));
        assert_eq!(l.divider.unwrap().x, 320.0);
        // Shares that would leave a pane under SPLIT_MIN are held at it.
        let tiny = a.with_split(true, false, 0.01);
        assert_eq!(tiny.text.w, SPLIT_MIN);
        let huge = a.with_split(true, false, 5.0);
        assert_eq!(huge.other.unwrap().w, SPLIT_MIN);
        assert_eq!(a.with_split(true, false, f32::NAN).text.w, 640.0);
        // Dragging: the pointer's x gives the share, clamped the same way.
        let d = half.divider.unwrap();
        assert_eq!(d.ratio_at(320.0), 0.25);
        assert_eq!(d.ratio_at(0.0), SPLIT_MIN / 1280.0);
        assert_eq!(d.ratio_at(5000.0), 1.0 - SPLIT_MIN / 1280.0);
        assert_eq!(d.ratio_at(f32::NAN), 0.5);
        // With the Files pane open the span starts at the text.
        let f = Areas::compute(1280.0, 800.0, true, 250.0, 0.0).with_split(true, false, 0.5);
        let fd = f.divider.unwrap();
        assert_eq!((fd.left, fd.right), (250.0, 1280.0));
        assert_eq!(fd.ratio_at(250.0 + 1030.0 * 0.4), 0.4);
        // The grab strip is a few px either side of the line, as high as the text.
        let g = d.grab(100.0, 500.0);
        assert!(g.contains(640.0, 300.0) && g.contains(637.5, 300.0) && g.contains(642.5, 300.0));
        assert!(!g.contains(630.0, 300.0) && !g.contains(650.0, 300.0));
        assert!(!g.contains(640.0, 99.0) && !g.contains(640.0, 601.0));
        // No split, no line.
        assert!(a.with_split(false, false, 0.5).divider.is_none());
        assert!(
            Areas::compute(500.0, 800.0, false, 250.0, 0.0)
                .with_split(true, false, 0.5)
                .divider
                .is_none()
        );
    }

    #[test]
    fn panes_give_way_to_the_text() {
        let a = Areas::compute(1280.0, 800.0, true, 250.0, 0.0);
        assert_eq!(a.files.unwrap().w, 250.0);
        assert_eq!(a.text.x, 250.0);
        assert_eq!(a.text.w, 1030.0);
        assert_eq!(a.text.y, TITLE_H + BAR_H);
        // A bar under the command bar pushes the body down and is part of the bar's region.
        let b = Areas::compute(1280.0, 800.0, true, 250.0, 34.0);
        assert_eq!(b.bar.h, BAR_H + 34.0);
        assert_eq!(b.text.y, a.text.y + 34.0);
        assert_eq!(b.text.h, a.text.h - 34.0);
        // The Files pane shrinks to keep the text at its minimum, then hides.
        let a = Areas::compute(560.0, 600.0, true, 250.0, 0.0);
        assert_eq!(a.files.unwrap().w, 200.0);
        assert_eq!(a.text.w, PAGE_MIN);
        let a = Areas::compute(500.0, 600.0, true, 250.0, 0.0);
        assert!(a.files.is_none());
        assert_eq!(a.text.w, 500.0);
        let a = Areas::compute(1280.0, 800.0, false, 250.0, 0.0);
        assert!(a.files.is_none());
        assert_eq!(a.text.x, 0.0);
    }

    #[test]
    fn results_panel_takes_the_bottom_of_the_text() {
        let a = Areas::compute(1280.0, 800.0, true, 250.0, 0.0);
        use crate::results::RESULTS_H;
        assert_eq!(a.with_results(false, RESULTS_H), a);
        let b = a.with_results(true, RESULTS_H);
        let p = b.results.unwrap();
        assert_eq!((p.x, p.w), (a.text.x, a.text.w));
        assert_eq!(p.h, crate::results::RESULTS_H);
        assert_eq!(b.text.bottom(), p.y);
        assert_eq!(p.bottom(), a.status.y);
        assert_eq!(b.files, a.files);
        // The dragged height is the panel's; the text keeps its minimum.
        let tall = a.with_results(true, 300.0);
        assert_eq!(tall.results.unwrap().h, 300.0);
        assert_eq!(tall.text.h, a.text.h - 300.0);
        let huge = a.with_results(true, 5000.0);
        assert_eq!(huge.text.h, crate::results::RESULTS_TEXT_MIN);
        // A low window gives the panel less, then none.
        let low = Areas::compute(1280.0, 420.0, false, 0.0, 0.0)
            .with_results(true, crate::results::RESULTS_H);
        assert_eq!(low.text.h, crate::results::RESULTS_TEXT_MIN);
        assert!(low.results.unwrap().h < crate::results::RESULTS_H);
        let lower = Areas::compute(1280.0, 300.0, false, 0.0, 0.0)
            .with_results(true, crate::results::RESULTS_H);
        assert!(lower.results.is_none());
        assert_eq!(Hit::ResultsRow(3).region(), Some(Region::Results));
        assert_eq!(
            Hit::ScrollBar(Scroller::Results).region(),
            Some(Region::Results)
        );
    }

    #[test]
    fn status_strip_runs_along_the_bottom() {
        for files in [false, true] {
            let a = Areas::compute(1280.0, 800.0, files, 300.0, 0.0);
            assert_eq!(a.status, Rect::new(0.0, 800.0 - STATUS_H, 1280.0, STATUS_H));
            assert_eq!(a.text.bottom(), a.status.y);
            if let Some(f) = a.files {
                assert_eq!(f.bottom(), a.status.y);
            }
        }
        // A window shorter than the chrome keeps every rectangle non-negative.
        let a = Areas::compute(520.0, 60.0, true, 250.0, 0.0);
        assert!(a.text.h >= 0.0 && a.status.h >= 0.0);
    }

    #[test]
    fn the_bar_has_two_boxes_and_three_options() {
        let mut ui = Ui::new();
        ui.find.set_text("a");
        ui.replace.set_text("b");
        assert_eq!(ui.field().text(), "a");
        ui.replace_open = true;
        ui.focus_field(BarField::Replace);
        assert_eq!(ui.field().text(), "b");
        assert_eq!(ui.field.hit(), Hit::Replace);
        // Closing the strip under the focused box gives the keyboard back to the text.
        ui.close_replace();
        assert!(!ui.find_focused && !ui.replace_open && ui.field == BarField::Find);
        // Closing it while the find box is focused leaves that focus alone.
        ui.replace_open = true;
        ui.focus_field(BarField::Find);
        ui.close_replace();
        assert!(ui.find_focused);
        ui.toggle_option(FindOpt::Word);
        ui.toggle_option(FindOpt::Regex);
        let o = ui.options();
        assert!(!o.match_case && o.whole_word && o.regex);
        assert!(ui.option(FindOpt::Word) && !ui.option(FindOpt::Case));
    }

    #[test]
    fn hits_belong_to_regions() {
        assert_eq!(Hit::Tab(0).region(), Some(Region::Title));
        assert_eq!(Hit::Find.region(), Some(Region::Bar));
        assert_eq!(Hit::Replace.region(), Some(Region::Bar));
        assert_eq!(Hit::FindOpt(FindOpt::Regex).region(), Some(Region::Bar));
        assert!(Hit::ReplaceAll.is_button() && !Hit::Replace.is_button());
        assert_eq!(Hit::Splitter.region(), Some(Region::Files));
        assert_eq!(Hit::ScrollBar(Scroller::TextH).region(), Some(Region::Text));
        assert_eq!(Hit::Backdrop.region(), None);
        assert!(Hit::Bar(BarItem::Open).is_button());
        assert!(!Hit::Text.is_button());
        for h in [Hit::Gutter, Hit::Fold(3), Hit::FoldBox(3), Hit::Bookmark(3)] {
            assert_eq!(h.region(), Some(Region::Text));
            assert!(!h.is_button());
        }
        let arrow = Hit::CopyChange {
            other: true,
            hunk: 2,
        };
        assert_eq!(arrow.region(), Some(Region::Other));
        assert_eq!(
            Hit::CopyChange {
                other: false,
                hunk: 2
            }
            .region(),
            Some(Region::Text)
        );
        assert!(!arrow.is_button());
    }
}

#[cfg(test)]
mod popup_tests {
    use super::*;
    use mdshared_text::Bitmap;
    use mdshared_ui::gfx::{Gfx, Painter};
    use mdshared_ui::menu::Item;
    use std::time::Duration;

    /// A parent with submenu items in its second and fourth rows, and the two-item submenu that goes
    /// beside it, both placed in a 600x400 window.
    fn cascade() -> Popup {
        let items = vec![
            Item::new(Act::Theme(ThemeChoice::Dark), "Dark"),
            Item::new(Act::ViewMenu, "View").hint("›"),
            Item::new(Act::Theme(ThemeChoice::Light), "Light"),
            Item::new(Act::MacroMenu, "Macro").hint("›"),
        ];
        let nodes = items
            .iter()
            .cloned()
            .map(|item| {
                if item.id.submenu().is_some() {
                    Node::submenu(
                        item,
                        vec![
                            Node::new(Item::new(Act::Theme(ThemeChoice::System), "A")),
                            Node::new(Item::new(Act::Theme(ThemeChoice::Light), "B")),
                        ],
                    )
                } else {
                    Node::new(item)
                }
            })
            .collect();
        let mut parent = Popup::cascade(
            PopupKind::Main,
            Menu::new(items, 400.0, 20.0, true),
            nodes,
            false,
        );
        place(&mut parent);
        parent
    }

    fn place(parent: &mut Popup) {
        let mut bm = Bitmap::new(600, 400);
        let mut gfx = Gfx::new();
        let mut p = Painter::new(&mut bm, &mut gfx, 1.0);
        parent.place_in(&mut p, Rect::new(0.0, 0.0, 600.0, 400.0));
    }

    /// The centre of the parent's row `i`, from the shared menu's own row layout.
    fn row(parent: &Popup, i: usize) -> (f32, f32) {
        let r = parent.root().row_rect(i);
        (r.cx(), r.cy())
    }

    #[test]
    fn resting_on_a_submenu_item_starts_the_dwell() {
        let mut parent = cascade();
        let t0 = Instant::now();
        let (x, y) = row(&parent, 1);
        assert!(parent.pointer(x, y, t0));
        assert_eq!(parent.root().hover, Some(1));
        assert_eq!(parent.deadline(), Some(t0 + SUBMENU_DWELL));
        // Moving within the same row keeps the first deadline.
        parent.pointer(x + 3.0, y, t0 + Duration::from_millis(100));
        assert_eq!(parent.deadline(), Some(t0 + SUBMENU_DWELL));
    }

    #[test]
    fn a_plain_item_or_leaving_cancels_the_dwell() {
        let mut parent = cascade();
        let t0 = Instant::now();
        let (x, y) = row(&parent, 1);
        parent.pointer(x, y, t0);
        let (x0, y0) = row(&parent, 0);
        parent.pointer(x0, y0, t0);
        assert_eq!(parent.deadline(), None);
        parent.pointer(x, y, t0);
        assert!(parent.deadline().is_some());
        parent.pointer(5.0, 5.0, t0);
        assert_eq!(parent.deadline(), None);
    }

    #[test]
    fn the_submenu_keeps_the_parent_lit_and_another_item_closes_it_after_a_rest() {
        let mut parent = cascade();
        parent.open_sub(PopupKind::View, false);
        place(&mut parent);
        let s = parent.sub().unwrap().row_rect(0);
        let t0 = Instant::now();
        let (x, y) = row(&parent, 1);
        parent.pointer(x, y, t0);
        assert!(parent.sub().is_some(), "the item that opened it keeps it");
        assert_eq!(parent.deadline(), None, "already open: no new dwell");
        // Into the submenu: the parent's item stays lit.
        parent.pointer(s.cx(), s.cy(), t0);
        assert_eq!(parent.root().hover, Some(1));
        assert!(parent.sub().unwrap().hover.is_some());
        // Outside both: nothing moves.
        parent.pointer(2.0, 390.0, t0);
        assert!(parent.sub().is_some());
        assert_eq!(parent.root().hover, Some(1));
        // Another item of the parent does not close it at once, only after a rest there.
        let (x2, y2) = row(&parent, 2);
        assert!(parent.pointer(x2, y2, t0));
        assert!(
            parent.sub().is_some(),
            "crossing another row keeps the submenu"
        );
        assert_eq!(parent.deadline(), Some(t0 + SUBMENU_DWELL));
        assert!(parent.tick(t0 + SUBMENU_DWELL));
        assert!(parent.sub().is_none(), "resting on a plain item closes it");
        assert_eq!(parent.deadline(), None);
    }

    /// The bug of 0.5.0: the pointer leaving the opener row sideways crosses the menu's padding,
    /// where no row is hovered, and that closed the submenu before the pointer reached it.
    #[test]
    fn the_pointer_reaches_the_submenu_across_the_padding_and_another_row() {
        let mut parent = cascade();
        parent.open_sub(PopupKind::View, false);
        place(&mut parent);
        let s = parent.sub().unwrap().row_rect(0);
        let t0 = Instant::now();
        let (x, y) = row(&parent, 1);
        parent.pointer(x, y, t0);
        let m = parent.root().rect();
        // Every px from the row's middle to the submenu, along the row and then into the strip
        // between the rows and the menu's edge.
        let mut px = x;
        let edge = if s.x < m.x { m.x } else { m.right() - 1.0 };
        let step = if edge < x { -1.0 } else { 1.0 };
        while (edge - px) * step >= 0.0 {
            parent.pointer(px, y, t0);
            assert!(parent.sub().is_some(), "closed at x = {px}");
            assert_eq!(
                parent.root().hover,
                Some(1),
                "the opener stays lit at x = {px}"
            );
            px += step;
        }
        let due = parent.deadline().expect("a rest on padding waits");
        assert!(!parent.tick(due - Duration::from_millis(1)));
        assert!(parent.tick(due));
        assert!(parent.sub().is_none(), "resting on padding closes it");
        parent.open_sub(PopupKind::View, false);
        place(&mut parent);
        // Diagonally, over the next row, and then into the submenu before the dwell is up.
        let (_, y2) = row(&parent, 2);
        parent.pointer(m.cx(), y2, due);
        assert!(parent.sub().is_some());
        assert!(parent.deadline().is_some());
        parent.pointer(s.cx(), s.cy(), due + Duration::from_millis(50));
        assert!(parent.sub().is_some());
        assert_eq!(parent.deadline(), None, "in the submenu nothing is pending");
        assert_eq!(parent.root().hover, Some(1));
        assert!(!parent.tick(due + SUBMENU_DWELL));
        assert!(parent.sub().is_some(), "no rest, no close");
    }

    #[test]
    fn resting_on_another_submenu_item_swaps_the_submenu() {
        let mut parent = cascade();
        parent.open_sub(PopupKind::View, false);
        place(&mut parent);
        let t0 = Instant::now();
        let other = 3;
        let (x, y) = row(&parent, other);
        parent.pointer(x, y, t0);
        assert_eq!(parent.sub_kind(), Some(PopupKind::View));
        assert_eq!(parent.deadline(), Some(t0 + SUBMENU_DWELL));
        assert!(parent.tick(t0 + SUBMENU_DWELL));
        assert_eq!(parent.sub_kind(), Some(PopupKind::Macro));
    }

    #[test]
    fn escape_and_left_discard_the_wait_before_closing_the_open_submenu() {
        for key in [KeyName::Escape, KeyName::Left] {
            let mut parent = cascade();
            parent.open_sub(PopupKind::View, false);
            place(&mut parent);
            let (x, y) = row(&parent, 3);
            let now = Instant::now();
            parent.pointer(x, y, now);
            assert_eq!(parent.sub_kind(), Some(PopupKind::View));
            assert!(parent.deadline().is_some());
            assert!(
                matches!(parent.key(&key), Outcome::Changed),
                "{key:?}: the root stays"
            );
            assert!(
                parent.sub().is_none(),
                "{key:?}: only the open submenu closes"
            );
            assert_eq!(
                parent.root().hover,
                Some(1),
                "{key:?}: the original opener stays lit"
            );
            assert!(
                !parent.tick(now + SUBMENU_DWELL),
                "{key:?}: no delayed open"
            );
        }
    }

    #[test]
    fn only_the_submenu_items_have_submenus() {
        assert_eq!(Act::RecentMenu.submenu(), Some(PopupKind::Recent));
        assert_eq!(Act::ViewMenu.submenu(), Some(PopupKind::View));
        assert_eq!(Act::MacroMenu.submenu(), Some(PopupKind::Macro));
        assert_eq!(Act::Theme(ThemeChoice::Dark).submenu(), None);
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[test]
fn r12_following_the_old_spelling_expands_the_renamed_folder() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("Trips");
    let new = dir.path().join("trips");
    let temporary = dir.path().join("rename-staging");
    std::fs::create_dir(&old).unwrap();
    if !new.is_dir() {
        return; // The test runs on an insensitive volume.
    }
    std::fs::write(old.join("note.md"), "Note").unwrap();
    let mut tree = FilesTree::default();
    tree.set_root(Some(dir.path().to_owned()));
    assert!(tree.expand_towards(&old.join("note.md")));
    std::fs::rename(&old, &temporary).unwrap();
    std::fs::rename(&temporary, &new).unwrap();
    tree.refresh();
    assert!(tree.rows()[0].expanded);
    assert!(tree.expanded.contains(&new) && !tree.expanded.contains(&old));
    assert!(tree.visible(&old.join("note.md")).is_some());
}

#[cfg(test)]
#[test]
fn files_tree_keeps_existing_case_distinct_folders_independent() {
    let dir = tempfile::tempdir().unwrap();
    let upper = dir.path().join("Trips");
    let lower = dir.path().join("trips");
    std::fs::create_dir(&upper).unwrap();
    if lower.is_dir() {
        return;
    }
    std::fs::create_dir(&lower).unwrap();
    std::fs::write(upper.join("note.md"), "Upper").unwrap();
    std::fs::write(lower.join("note.md"), "Lower").unwrap();
    let mut tree = FilesTree::default();
    tree.set_root(Some(dir.path().to_owned()));
    assert!(tree.expand_towards(&upper.join("note.md")));
    tree.refresh();
    assert!(
        tree.rows()
            .iter()
            .any(|row| row.path == upper && row.expanded)
    );
    assert!(
        tree.rows()
            .iter()
            .any(|row| row.path == lower && !row.expanded)
    );
}

#[cfg(test)]
#[test]
fn r13_files_expansion_uses_native_path_names() {
    #[cfg(unix)]
    let (a, b) = {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        (
            OsStr::from_bytes(b"folder-\x80"),
            OsStr::from_bytes(b"folder-\x81"),
        )
    };
    #[cfg(windows)]
    let (a, b) = {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        (
            OsString::from_wide(&[0xd800]),
            OsString::from_wide(&[0xd801]),
        )
    };
    let (a, b) = (Path::new(&a), Path::new(&b));
    assert_eq!(a.to_string_lossy(), b.to_string_lossy());
    assert_ne!(files_path_key_for(a, false), files_path_key_for(b, false));
}
