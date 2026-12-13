//! What clicks, menu items and shortcuts do, and the wakes from worker threads and the loop's
//! timers. Adapted from the viewer's `bins/mdv-app/src/app/commands.rs`.

use super::*;
use crate::commands::CommandId as C;
use crate::docs::{Doc, EditOp, SaveFailed};
use crate::image_paste;
use crate::ui::{Act, After, BarField, BarItem, EditAct, PaneFace, Pending, Popup};
use crate::updater;
use mdedit_core::blocks::{Fence, ListKind};
use mdedit_core::find::Query;
use mdedit_core::limits::COPY_LIMIT;
use mdedit_core::lines;
use mdedit_core::save::SaveError;
use mdedit_core::table::TableOp;

/// How long after the last edit the find marks are searched for again.
pub(super) const REFIND_DELAY: Duration = Duration::from_millis(300);
/// What `--type-steps` types, over and over.
const TYPE_TEXT: &str = "the quick brown fox jumps over the lazy dog ";

/// What a paste takes from the clipboard: its text, and the HTML beside it when that was read.
pub(super) struct Clip {
    pub text: String,
    pub html: Option<String>,
}

impl Clip {
    pub fn text(text: String) -> Clip {
        Clip { text, html: None }
    }
}

/// The clipboard's text and HTML for Ctrl+V and Ctrl+Shift+V: the system's, or in a test the
/// one it set ([`clipboard::set`]), since not every CI machine has a clipboard and the tests run
/// side by side.
pub(super) mod clipboard {
    #[cfg(not(test))]
    pub use crate::platform::{clipboard_html as html, clipboard_text as text};

    #[cfg(test)]
    thread_local! {
        static CLIP: std::cell::RefCell<Option<super::Clip>> = const { std::cell::RefCell::new(None) };
    }

    /// Puts `clip` on this test thread's clipboard.
    #[cfg(test)]
    pub fn set(clip: super::Clip) {
        CLIP.with(|c| *c.borrow_mut() = Some(clip));
    }

    #[cfg(test)]
    pub fn text() -> Option<String> {
        CLIP.with(|c| c.borrow().as_ref().map(|c| c.text.clone()))
    }

    #[cfg(test)]
    pub fn html() -> Option<String> {
        CLIP.with(|c| c.borrow().as_ref().and_then(|c| c.html.clone()))
    }
}

/// The command for the mode the Preview button opens.
pub(super) fn preview_command(mode: mdedit_core::prefs::PreviewMode) -> C {
    use mdedit_core::prefs::PreviewMode;
    match mode {
        PreviewMode::Window => C::PreviewPane,
        PreviewMode::Viewer => C::PreviewInViewer,
        PreviewMode::SideBySide => C::PreviewSideBySide,
    }
}

/// How a Save as went: written, not done, or (off Windows) asked of a dialog still open.
enum SaveAs {
    #[cfg_attr(not(windows), allow(dead_code))]
    Saved,
    Cancelled,
    #[cfg_attr(windows, allow(dead_code))]
    Waiting,
}

pub(super) const HISTORY_EXIT_CHOICE: &str = "Saved instructions are still waiting. Close again to exit without saving the session, or keep waiting.";

impl App {
    // ---- activation and commands -------------------------------------------------------------

    /// The left pane shows `face`, opened if it was shut. The library is read when it is shown.
    pub(super) fn show_pane_face(&mut self, face: PaneFace) {
        if face != PaneFace::Notes {
            // A read of the notes the pane no longer shows is not wanted.
            self.library_read_abandon();
        }
        let shown = self.ui.panes.files && self.ui.library.on;
        self.ui.set_pane_face(face);
        if face == PaneFace::Notes {
            let loaded = !self.docs.library_stamp.dir.as_os_str().is_empty();
            self.library_rows();
            // Shown again: the notes' times read anew, the notes edited elsewhere meanwhile
            // (review of #53, F13). A first read starts its own.
            if loaded && !shown {
                self.library_times_refresh();
            }
        }
    }

    pub(super) fn activate(&mut self, hit: Hit) {
        match hit {
            Hit::WinMin => {
                if let Some(w) = &self.window {
                    w.set_minimized(true);
                }
            }
            Hit::WinMax => self.toggle_maximized(),
            Hit::WinClose => self.request(After::Exit),
            Hit::NewTab => self.command(C::NewFile),
            // A pinned tab's button is its pin: pressing it unpins the tab.
            Hit::TabClose(i) if self.docs.tabs.get(i).is_some_and(|d| d.pinned) => {
                self.docs.set_pinned(i, false);
            }
            Hit::TabClose(i) => self.close_tab(i),
            Hit::UpdateGo => self.install_update(),
            Hit::UpdateRestart => self.request(After::Restart),
            Hit::UpdateClose => self.docs.updates.dismiss(),
            Hit::CrashOpen | Hit::CrashCopy | Hit::CrashClose => self.crash_bar(hit),
            Hit::StaleClose | Hit::StaleKeep | Hit::StaleDismiss => self.stale_bar(hit),
            Hit::RenameGo | Hit::RenameKeep | Hit::RenameDismiss => self.rename_bar(hit),
            Hit::StatusLanguage => self.open_languages(),
            Hit::AiBarGo => self.ai_bar_go(),
            Hit::AiBarClose => {
                self.ai_bar_close();
            }
            // The format bar's buttons act on the text, which keeps the keyboard.
            Hit::Format(id) => {
                self.ui.find_focused = false;
                self.command(id);
            }
            Hit::FormatMore => self.open_popup(crate::format_bar::MORE_MENU),
            Hit::StatusEol => self.open_popup(PopupKind::Eol),
            Hit::StatusEncoding => self.open_popup(PopupKind::Encoding),
            Hit::Bar(item) => match item {
                BarItem::New => self.command(C::NewFile),
                BarItem::Open => self.command(C::OpenFiles),
                BarItem::Save => self.command(C::Save),
                BarItem::Reload => self.command(C::Reload),
                BarItem::Recent => self.command(C::OpenRecent),
                BarItem::Files => self.command(C::ToggleFiles),
                BarItem::Library => self.command(C::ToggleLibraryPane),
                BarItem::Preview => {
                    self.command(preview_command(crate::chrome::button_mode(&self.docs)))
                }
                BarItem::PreviewMenu => self.open_popup(PopupKind::Preview),
                BarItem::AiEdit => self.open_popup(PopupKind::Ai),
                BarItem::FindPrev => self.command(C::FindPrevious),
                BarItem::FindNext => self.command(C::FindNext),
                BarItem::Theme => self.command(C::Theme),
                BarItem::More => self.open_popup(PopupKind::Main),
            },
            Hit::FindClear => {
                self.ui.find.clear();
                self.docs.find_clear();
                self.ui.focus_field(BarField::Find);
                self.caret_reset();
            }
            Hit::ReplaceOne => self.command(C::ReplaceNext),
            Hit::ReplaceAll => self.command(C::ReplaceAll),
            Hit::ReplaceClose => self.close_replace(),
            Hit::InSelection => {
                if let Some(r) = self.docs.active_ready_mut() {
                    r.view.scope_on = !r.view.scope_on;
                    r.fit_current_to_scope();
                }
            }
            Hit::FindOpt(opt) => {
                self.ui.toggle_option(opt);
                self.find_changed();
            }
            Hit::FilesRow(i) => {
                let Some(row) = self.ui.tree.rows().get(i).cloned() else {
                    return;
                };
                if row.is_dir {
                    self.ui.tree.toggle(i);
                } else {
                    self.open(&row.path);
                }
            }
            Hit::FilesFolder | Hit::FilesOpenFolder => self.command(C::OpenFolder),
            Hit::OutlineRow(i) => {
                if let Some(line) = self.ui.outline.symbols.get(i).map(|s| s.line) {
                    self.docs.go_to(line + 1, 1);
                    self.ui.find_focused = false;
                    self.caret_reset();
                }
            }
            // The switch of the face already shown does nothing: it never closes the pane.
            Hit::PaneFace(face) => self.show_pane_face(face),
            // The plus button of the Notes head opens the pane's empty-space menu under itself.
            Hit::LibraryAdd => {
                if self.ui.popup_kind() == Some(PopupKind::LibraryEmpty) {
                    self.ui.popup = None;
                } else if let Some(r) = self.hit_rect(Hit::LibraryAdd) {
                    let cues = self.ui.keyboard;
                    self.library_empty_menu(r.right(), r.bottom() + 4.0, true, cues);
                }
            }
            // The sort button opens its menu under itself, right-aligned to it.
            Hit::LibrarySort => {
                if self.ui.popup_kind() == Some(PopupKind::LibrarySort) {
                    self.ui.popup = None;
                } else if let Some(r) = self.hit_rect(Hit::LibrarySort) {
                    let cues = self.ui.keyboard;
                    self.library_sort_menu(r.right(), r.bottom() + 4.0, cues);
                }
            }
            Hit::LibraryRow(i) => self.library_row(i),
            Hit::LibraryNewGroup => self.library_act(crate::ui::LibAct::NewGroup, 0),
            Hit::LibraryAddOpen => self.command(C::LibraryAdd),
            Hit::ResultsRow(i) => {
                self.go_to_result(i);
                // A click leaves the keyboard in the panel, for Up and Down from that row.
                self.ui.results.set_focus(true);
            }
            Hit::ResultsClose => self.close_results(),
            Hit::ResultsReplaceAll => self.replace_all_in_files(),
            Hit::ResultsUndo => self.replace_undo(),
            Hit::LibraryPlanShow => {
                self.plan_show();
            }
            Hit::LibraryPlanDrop => self.plan_drop(),
            Hit::ResultsUndoRun => {
                if let Some(path) = self
                    .ui
                    .results
                    .replace
                    .outcome
                    .as_ref()
                    .and_then(|o| o.run.clone())
                {
                    self.run_undo_ask(path);
                }
            }
            Hit::ResultsNext => {
                if let Some(path) = self
                    .ui
                    .results
                    .replace
                    .outcome
                    .as_ref()
                    .and_then(|o| o.next.clone())
                {
                    self.task_open_parts_from(path);
                }
            }
            Hit::DlgRunShow => {
                if let Some(run) = self.ui.runs.list.get(self.ui.runs.sel) {
                    let path = run.path.clone();
                    self.run_show(&path);
                }
            }
            Hit::DlgRunUndo => {
                if let Some(run) = self.ui.runs.list.get(self.ui.runs.sel) {
                    let path = run.path.clone();
                    self.run_undo_ask(path);
                }
            }
            Hit::DlgOpenBin => self.open_bin(),
            Hit::DlgRunFinish => {
                if let Some(run) = self.ui.runs.list.get(self.ui.runs.sel) {
                    let path = run.path.clone();
                    self.run_finish(path);
                }
            }
            Hit::ResultsCancel => self.ui.results.replace.cancel(),
            Hit::EmptyOpen => self.command(C::OpenFiles),
            Hit::EmptyNew => self.command(C::NewFile),
            Hit::EmptyRecent(i) => {
                if let Some(p) = self.docs.recents.paths().get(i).cloned() {
                    self.open(&p);
                }
            }
            Hit::DlgButton(n) => match self.ui.dialog.as_ref().map(|d| d.kind) {
                Some(kind) if kind.is_confirm() => self.answer(n),
                Some(DialogKind::ReplaceFiles) => self.replace_dialog_button(n),
                Some(DialogKind::Runs) if n == 0 => self.close_dialog(),
                // Button 0 is the answer, as the drawing puts it first; anything else closes.
                Some(DialogKind::RunUndo) if n == 0 => self.confirm_run_undo(),
                Some(DialogKind::Recent) if n == 1 => self.docs.recents.clear(),
                Some(DialogKind::Macros) if n == 1 => self.macros.delete_all_saved(),
                Some(DialogKind::About) if n == 1 => {
                    // The answer shows in the window (the bar or a toast), so the dialog goes.
                    self.close_dialog();
                    if matches!(self.docs.updates.stage(), updater::Stage::Available(_)) {
                        self.install_update();
                    } else if self.docs.updates.relaunch_target().is_some() {
                        self.request(After::Restart);
                    } else {
                        self.check_for_updates();
                    }
                }
                Some(DialogKind::About) if n == 2 => {
                    self.docs.check_updates = !self.docs.check_updates;
                }
                _ => self.close_dialog(),
            },
            Hit::DlgOpen(i)
                if self.ui.dialog.as_ref().map(|d| d.kind) == Some(DialogKind::Runs) =>
            {
                self.select_run(i);
            }
            Hit::DlgOpen(i)
                if self.ui.dialog.as_ref().map(|d| d.kind) == Some(DialogKind::ReplaceFiles) =>
            {
                if let Some(c) = self.ui.results.replace.confirm.as_mut() {
                    c.toggle(i);
                    c.cursor = i;
                }
            }
            Hit::DlgOpen(i)
                if self.ui.dialog.as_ref().map(|d| d.kind) == Some(DialogKind::Macros) =>
            {
                if self.macros.use_saved(i) {
                    self.close_dialog();
                    self.play_macro(false);
                }
            }
            Hit::DlgRemove(i)
                if self.ui.dialog.as_ref().map(|d| d.kind) == Some(DialogKind::Macros) =>
            {
                self.macros.delete_saved(i);
            }
            Hit::DlgOpen(i) => {
                if let Some(p) = self.docs.recents.paths().get(i).cloned() {
                    self.open(&p);
                    self.close_dialog();
                }
            }
            Hit::DlgRemove(i) => {
                if let Some(p) = self.docs.recents.paths().get(i).cloned() {
                    self.docs.recents.remove(&p);
                }
            }
            _ => {}
        }
        self.redraw();
    }

    /// The find box's text goes to the front of the remembered queries.
    pub(super) fn remember_find(&mut self) {
        let text = self.ui.find.text().to_string();
        self.ui.find_recall.push(&text);
    }

    /// The replace strip closes, and with it the range Replace was limited to.
    pub(super) fn close_replace(&mut self) {
        self.ui.close_replace();
        self.docs.clear_replace_scope();
    }

    /// The find box's text as a query for a search of files or tabs, or a toast saying why
    /// there is none.
    fn search_query(&mut self) -> Option<Query> {
        let text = self.ui.find.text().to_string();
        if text.is_empty() {
            self.command(C::Find);
            self.docs.set_toast(strings::FIND_WHAT);
            return None;
        }
        self.remember_find();
        let query = Query::new(&text, self.ui.options());
        if query.is_none() {
            self.docs.set_toast(strings::BAD_PATTERN);
        }
        query
    }

    /// Looks for the find box's text in the files of the Files pane's folder, or of the active
    /// file's folder when no folder is open, on a worker thread.
    pub(super) fn find_in_files(&mut self) {
        if self.ui.results.replace.busy() {
            self.docs.set_toast(strings::REPLACE_BUSY);
            return;
        }
        let Some(query) = self.search_query() else {
            return;
        };
        let open = self.ui.tree.root().map(Path::to_path_buf).or_else(|| {
            let path = self.docs.active_doc()?.path.as_ref()?;
            path.parent().map(Path::to_path_buf)
        });
        // A folder typed in the panel's box is looked in instead (a relative one from the open
        // folder).
        let typed = self.ui.results.folder.text().trim().to_string();
        let root = if typed.is_empty() {
            open
        } else {
            let p = PathBuf::from(&typed);
            match open {
                Some(base) if p.is_relative() => Some(base.join(p)),
                _ => Some(p),
            }
        };
        let Some(root) = root else {
            self.docs.set_toast(strings::NO_SEARCH_FOLDER);
            return;
        };
        if !root.exists() {
            self.docs.set_toast(strings::NO_FOLDER_THERE);
            return;
        }
        let filter = mdedit_core::search::NameFilter::parse(self.ui.results.kinds.text());
        let (load, waker) = (self.docs.load_options(), self.docs.waker());
        self.ui
            .results
            .start_tree(&root, query, load, filter, waker);
        self.ui
            .results
            .remember_tree_tabs(self.docs.tabs.iter().filter_map(crate::results::TabRev::of));
    }

    /// Looks for the find box's text in every open tab, in the text as it is now.
    pub(super) fn find_in_tabs(&mut self) {
        if self.ui.results.replace.busy() {
            self.docs.set_toast(strings::REPLACE_BUSY);
            return;
        }
        let Some(query) = self.search_query() else {
            return;
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut left_out = false;
        let mut tabs = Vec::new();
        let mut revisions = Vec::new();
        for d in &self.docs.tabs {
            // A tab not read yet, or with more text than is searched while the window waits.
            let Some(r) = d
                .ready()
                .filter(|r| r.buffer.len_bytes() <= crate::results::TAB_BYTES_MAX)
            else {
                left_out = true;
                continue;
            };
            let max = crate::results::TAB_HITS_MAX;
            let (hits, more) = mdedit_core::search::in_buffer(&r.buffer, &query, max, &cancel);
            revisions.push((d.id, r.text_revision, d.path.as_deref()));
            tabs.push((d.id, d.name(), d.path.clone(), hits, more));
        }
        self.ui.results.set_tabs(query.text(), tabs, left_out);
        self.ui.results.set_tab_search(query, &revisions);
        let load = self.docs.load_options();
        self.ui.results.set_load(load);
    }

    /// Keeps the results panel true to the tabs it lists matches of; nothing at all while the
    /// panel is closed.
    pub(super) fn results_sync(&mut self, now: Instant) -> Option<Instant> {
        if !self.ui.results.open {
            return None;
        }
        let docs = &self.docs;
        let tabs = docs.tabs.iter().filter_map(crate::results::TabRev::of);
        let snapshot = |id: mdedit_highlight::DocId| {
            let d = docs.tabs.iter().find(|d| d.id == id)?;
            Some((d.ready()?.buffer.clone(), d.name()))
        };
        let waker = docs.waker();
        self.ui.results.sync(tabs, now, &snapshot, &waker)
    }

    /// Gives the keyboard to the results panel; the row the keyboard is on is the last one gone
    /// to, or the first match.
    pub(super) fn focus_results(&mut self) {
        if !self.ui.results.open {
            return;
        }
        self.ui.find_focused = false;
        self.ui.results.set_focus(true);
        if self.ui.results.selected.is_none()
            && let Some(row) = self.ui.results.step(true)
        {
            self.ui.results.select(row);
        }
    }

    /// Keys for the results panel while it has the keyboard. True when the key was used; the
    /// shortcuts (F4, Ctrl+F and the rest) are left to the commands.
    pub(super) fn results_key(&mut self, name: &crate::keys::KeyName, mods: Mods) -> bool {
        use crate::keys::KeyName;
        use crate::results::Nav;
        if mods.ctrl || mods.alt {
            return false;
        }
        let page = (self.ui.results.view / crate::results::ROW)
            .floor()
            .max(1.0) as usize;
        let nav = match name {
            KeyName::Up => Nav::Up,
            KeyName::Down => Nav::Down,
            KeyName::Home => Nav::Home,
            KeyName::End => Nav::End,
            KeyName::PageUp => Nav::PageUp(page),
            KeyName::PageDown => Nav::PageDown(page),
            KeyName::Enter => {
                // The match opens and the keyboard goes back to the text, to edit there.
                if let Some(row) = self
                    .ui
                    .results
                    .selected
                    .or_else(|| self.ui.results.step(true))
                {
                    self.go_to_result(row);
                }
                return true;
            }
            // As in the find box: the keyboard goes back to the text.
            KeyName::Escape => {
                self.ui.results.set_focus(false);
                self.caret_reset();
                return true;
            }
            // Keys of the text that the panel keeps from it.
            KeyName::Left
            | KeyName::Right
            | KeyName::Backspace
            | KeyName::Delete
            | KeyName::Tab => {
                return true;
            }
            _ => return false,
        };
        if let Some(row) = self.ui.results.nav(nav) {
            self.ui.results.select(row);
        }
        true
    }

    /// Opens the file or tab of a row of the results and selects the match there.
    fn go_to_result(&mut self, row: usize) {
        let Some((path, doc, range)) = self.ui.results.target(row) else {
            return;
        };
        let open = doc
            .and_then(|id| self.docs.index_of_id(id))
            .or_else(|| path.as_deref().and_then(|p| self.docs.index_of(p)));
        if open.is_some_and(|i| {
            !self
                .ui
                .results
                .check_destination(row, &range, &self.docs.tabs[i], &self.docs.waker())
        }) || self.ui.results.is_stale(row)
        {
            self.docs.set_toast(strings::RESULT_STALE);
            return;
        }
        let i = match (open, path) {
            (Some(i), _) => {
                self.docs.activate(i);
                i
            }
            (None, Some(p)) if p.is_file() => self.docs.open(&p),
            (None, Some(p)) => {
                self.open(&p);
                return;
            }
            (None, None) => {
                self.docs.set_toast(strings::RESULT_TAB_CLOSED);
                return;
            }
        };
        let source = if self.docs.tabs[i].ready().is_none() {
            self.ui.results.match_source(row)
        } else {
            None
        };
        self.ui.results.select(row);
        self.docs.select_in(i, range, source);
        self.ui.find_focused = false;
        self.ui.results.set_focus(false);
        self.caret_reset();
    }

    /// Opens a file in a tab, or says why not.
    pub(super) fn open(&mut self, path: &Path) {
        if path.is_dir() {
            self.set_folder(path.to_path_buf());
            return;
        }
        if !path.exists() {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into(),
            );
            self.docs
                .set_toast(&format!("{name}: the file is not there"));
            self.docs.recents.remove(path);
            return;
        }
        self.docs.open(path);
        self.library_opened(path);
        self.caret_reset();
    }

    pub(super) fn act(&mut self, act: Act) {
        match act {
            Act::Cmd(id) => self.command(id),
            Act::TabCmd(id, i) => self.tab_command(id, i),
            Act::Recent(path) => self.open(&path),
            Act::RecentMenu => self.open_popup(PopupKind::Recent),
            Act::ViewMenu => self.open_popup(PopupKind::View),
            Act::MacroMenu => self.open_popup(PopupKind::Macro),
            Act::LibraryMenu => self.open_popup(PopupKind::Library),
            Act::AiPrompt(k) => self.ai_saved(k),
            Act::AiEditPrompt(k) => self.ai_edit_saved(k),
            Act::Library(op, i) => self.library_act(op, i),
            Act::LibrarySort(sort) => self.library_set_sort(sort),
            Act::LinesMenu
            | Act::ConvertMenu
            | Act::MarkdownMenu
            | Act::TableMenu
            | Act::AiMenu => {
                if let (Some(kind), Some(sub)) = (self.ui.popup_kind(), act.submenu()) {
                    self.open_sub(kind, sub, false);
                }
            }
            Act::PlaySaved(i) => {
                if self.macros.use_saved(i) {
                    self.play_macro(false);
                }
            }
            Act::Eol(to) => {
                self.docs.seal();
                self.edit(EditOp::LineEndings(to));
            }
            Act::SaveIn(encoding) => {
                self.docs.save_in(encoding);
            }
            Act::ReadAs(encoding) => {
                // Unsaved changes would be lost: `request` asks first.
                if let Some(doc) = self.docs.active_doc().filter(|d| d.path.is_some()) {
                    self.request(After::ReadAs(doc.id, encoding));
                }
            }
            Act::Theme(choice) => self.set_theme(choice),
            Act::PreviewDefault(mode) => {
                let mut p = self.docs.prefs.clone();
                p.preview_mode = mode;
                self.set_prefs(p);
            }
            Act::Complete(n) => self.accept_completion(n),
            Act::Opt(opt) => {
                self.ui.toggle_option(opt);
                self.find_changed();
            }
            Act::Edit(edit) => {
                let f = self.ui.field_mut();
                let changed = match edit {
                    EditAct::Cut => {
                        f.has_selection()
                            && platform::set_clipboard_text(f.selected_text())
                            && f.delete_selection()
                    }
                    EditAct::Copy => {
                        if f.has_selection() {
                            platform::set_clipboard_text(f.selected_text());
                        }
                        false
                    }
                    // A search is one line here, and only that much is read.
                    EditAct::Paste => match platform::clipboard_line() {
                        Some(text) => f.insert(&text),
                        None => false,
                    },
                    EditAct::SelectAll => {
                        f.select_all();
                        false
                    }
                };
                self.ui.find_focused = true;
                if changed && self.ui.field == BarField::Find {
                    self.find_changed();
                }
                self.caret_reset();
            }
        }
        self.redraw();
    }

    /// Copies the selection as it is in the buffer. True when it is on the clipboard.
    /// The bookmarked lines to the clipboard, one per line. `false` (with a toast) when there
    /// are none, they are too large, or the clipboard did not take them.
    fn copy_bookmarked(&mut self) -> bool {
        let Some(r) = self.docs.active_ready() else {
            return false;
        };
        let eol = r.info.eol.dominant();
        let text = lines::marked_lines_text(&r.buffer, &r.bookmarks, eol, COPY_LIMIT);
        let Some(text) = text else {
            let none = r.bookmarks.is_empty();
            self.docs.set_toast(if none {
                strings::NO_BOOKMARKS
            } else {
                strings::COPY_TOO_LARGE
            });
            return false;
        };
        if !platform::set_clipboard_text(&text) {
            self.docs.fail_toast("Could not copy to the clipboard");
            return false;
        }
        true
    }

    pub(super) fn copy(&mut self) -> bool {
        let Some(r) = self.docs.active_ready() else {
            return false;
        };
        // Several selections go one to a line, in the order they are in the text.
        let (list, _) = r.all_sels();
        // A column selection keeps its empty rows (a short line, an empty one), so that the
        // text pasted back into as many carets lands on the same rows.
        let column = r
            .view
            .column
            .is_some_and(|c| (c.4, c.5) == (r.view.sel, r.view.extra.len()));
        let mut ranges: Vec<_> = list
            .iter()
            .map(|s| s.range())
            .filter(|r| column || !r.is_empty())
            .collect();
        if ranges.iter().all(|r| r.is_empty()) {
            ranges.clear();
        }
        let eol = r.info.eol.dominant();
        let total: usize = ranges.iter().map(|r| r.len() + eol.len()).sum();
        if ranges.is_empty() {
            return false;
        }
        if total > COPY_LIMIT + eol.len() {
            self.docs.set_toast(strings::COPY_TOO_LARGE);
            return false;
        }
        let mut text = String::with_capacity(total);
        for (k, range) in ranges.into_iter().enumerate() {
            if k > 0 {
                text.push_str(eol);
            }
            for piece in r.buffer.chunks(range) {
                text.push_str(piece);
            }
        }
        if !platform::set_clipboard_text(&text) {
            self.docs.fail_toast("Could not copy to the clipboard");
            return false;
        }
        true
    }

    // ---- editing -----------------------------------------------------------------------------

    /// Sets the text size. The first visible line stays where it is: the scroll is in lines.
    pub(super) fn set_zoom(&mut self, zoom: u32) {
        let zoom = zoom.clamp(metrics::ZOOM_MIN, metrics::ZOOM_MAX);
        if zoom != self.docs.zoom {
            self.preview_cancel_picture();
            self.docs.zoom = zoom;
            self.view.zoom = zoom;
            self.redraw();
        }
    }

    /// Applies an editing command to the active document. True when the text changed.
    pub(super) fn edit(&mut self, op: EditOp) -> bool {
        if self.disk_busy() {
            return false;
        }
        let changed = self.docs.edit(op, self.service.as_ref());
        if changed && self.docs.find_stale() {
            self.find_due = Some(Instant::now() + REFIND_DELAY);
        }
        self.caret_reset();
        self.redraw();
        changed
    }

    fn paste(&mut self) {
        let Some(text) = clipboard::text().filter(|t| !t.is_empty()) else {
            self.paste_image();
            return;
        };
        // The HTML is read only when it can be used: the setting is on and the document is
        // Markdown or has no file yet.
        let html = if self.rich_paste_here() {
            clipboard::html()
        } else {
            None
        };
        self.paste_clip(Clip { text, html }, false);
    }

    /// Whether Ctrl+V turns rich text into Markdown in the document in front: "Paste rich text
    /// as Markdown" is on, and the document is Markdown or has no file yet (a new note). A new
    /// document whose language was chosen, and is not Markdown, is not: it takes the plain text
    /// as a saved file of that language does.
    fn rich_paste_here(&self) -> bool {
        self.docs.prefs.paste_rich
            && self.docs.active_doc().is_some_and(|d| {
                d.is_markdown() || (d.path.is_none() && !d.ready().is_some_and(|r| r.language_set))
            })
    }

    /// Pastes clipboard text at the caret. `plain` (Ctrl+Shift+V) puts it in as it is; otherwise
    /// the path of an image file becomes a link to the image in a saved Markdown document, and
    /// HTML beside the text becomes Markdown when that setting is on.
    pub(super) fn paste_clip(&mut self, clip: Clip, plain: bool) {
        if clip.text.is_empty() {
            return;
        }
        if plain {
            self.edit(EditOp::Paste(&clip.text));
            return;
        }
        // The path of an image file, as text (Explorer's Copy as path, a terminal): in a saved
        // Markdown document it becomes a link to the image, as the copied file itself does.
        let doc = self
            .docs
            .active_doc()
            .filter(|d| d.is_markdown())
            .and_then(|d| d.path.clone());
        if let Some((doc, file)) = doc.zip(image_paste::image_path_in_text(&clip.text)) {
            self.paste_image_files(Some(&doc), &[file]);
            return;
        }
        let markdown = clip
            .html
            .as_deref()
            .filter(|_| self.rich_paste_here())
            .and_then(mdshared_app::html_md::to_markdown);
        self.edit(EditOp::Paste(markdown.as_deref().unwrap_or(&clip.text)));
    }

    /// A paste with no text on the clipboard: an image goes beside a saved Markdown document as
    /// a PNG and its link goes in at the caret, as one undo step (the file stays). An unsaved
    /// document has no folder yet, so it only says so. Anything else is left as it was.
    fn paste_image(&mut self) {
        let Some(doc) = self.docs.active_doc() else {
            return;
        };
        let path = doc.path.clone();
        if path.is_some() && !doc.is_markdown() {
            return;
        }
        // Image files copied in the file manager: a link to each, not their pixels.
        let files = platform::clipboard_files();
        if !files.is_empty() {
            if files.iter().all(|f| image_paste::is_image_file(f)) {
                self.paste_image_files(path.as_deref(), &files);
            }
            return;
        }
        if let Some(png) = platform::clipboard_png() {
            self.paste_document_png(path, &png);
            #[cfg(target_os = "macos")]
            return;
        }
        #[cfg(target_os = "macos")]
        if let Some(tiff) = platform::clipboard_tiff() {
            let Some(path) = path else {
                self.docs.set_toast(image_paste::SAVE_FIRST);
                return;
            };
            let (id, revision) = (doc.id, doc.revision);
            let caret = doc.ready().map(|ready| {
                (
                    ready.history.state(),
                    ready.view.sel,
                    ready.view.extra.clone(),
                )
            });
            self.paste_tiff(tiff, move |app, png| {
                if app.docs.active_doc().is_some_and(|d| {
                    d.id == id
                        && d.revision == revision
                        && d.path.as_ref() == Some(&path)
                        && d.ready()
                            .map(|r| (r.history.state(), r.view.sel, r.view.extra.clone()))
                            == caret
                }) {
                    app.paste_document_png(Some(path), &png);
                } else {
                    app.docs
                        .fail_toast("The editing position changed before the image was ready.");
                }
            });
        }
    }

    fn paste_document_png(&mut self, path: Option<PathBuf>, png: &[u8]) {
        let Some(path) = path else {
            self.docs.set_toast(image_paste::SAVE_FIRST);
            return;
        };
        match image_paste::save_png(&path, png) {
            Ok(saved) => {
                if self.edit(EditOp::Paste(&saved.link)) {
                    self.docs
                        .confirm_toast(&image_paste::saved_toast(&saved.name));
                } else {
                    // The text could not go in (a read-only document): no stray file.
                    let _ = std::fs::remove_file(&saved.path);
                }
            }
            Err(e) => self
                .docs
                .fail_toast(&format!("Could not save the image: {e}")),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn paste_tiff(
        &mut self,
        tiff: Vec<u8>,
        finish: impl FnOnce(&mut App, Vec<u8>) + 'static,
    ) {
        if self.clipboard_image.is_some() {
            return;
        }
        use super::disk_scan::{ReadLane, WindowOrigin};
        let origin = WindowOrigin::of(self, ReadLane::Clipboard);
        let wake = self.docs.waker();
        match self.clipboard_worker.start(
            "clipboard-image",
            move || wake(Wake::ClipboardImage),
            move |_| platform::tiff_to_png(&tiff),
        ) {
            Ok(scan) => self.clipboard_image = Some((scan, origin, Box::new(finish))),
            Err(e) => self
                .docs
                .fail_toast(&format!("The image could not be converted: {e}")),
        }
    }

    #[cfg(target_os = "macos")]
    fn take_clipboard_image(&mut self) {
        if self.disk_busy() {
            return;
        }
        if let Some(png) = self
            .clipboard_image
            .as_ref()
            .and_then(|(scan, _, _)| scan.take())
            && let Some((_, origin, finish)) = self.clipboard_image.take()
        {
            if !origin.current(self, super::disk_scan::ReadLane::Clipboard) {
                return;
            }
            if let Some(png) = png {
                finish(self, png);
            } else {
                self.docs
                    .fail_toast("The clipboard image could not be converted.");
            }
            self.redraw();
        }
    }

    /// Image files from the clipboard: a link to each goes in at the caret, one to a line, as
    /// one undo step. A file with no path from the document's folder (another drive) is copied
    /// beside the document first.
    fn paste_image_files(&mut self, doc: Option<&Path>, files: &[PathBuf]) {
        let Some(doc) = doc else {
            self.docs.set_toast(image_paste::SAVE_FIRST);
            return;
        };
        let mut links = Vec::with_capacity(files.len());
        let mut copies = Vec::new();
        for f in files {
            match image_paste::link_to_file(doc, f) {
                Ok((link, copy)) => {
                    links.push(link);
                    copies.extend(copy);
                }
                Err(e) => {
                    for c in &copies {
                        let _ = std::fs::remove_file(&c.path);
                    }
                    self.docs
                        .fail_toast(&format!("Could not copy the image: {e}"));
                    return;
                }
            }
        }
        if !self.edit(EditOp::Paste(&links.join("\n"))) {
            // The text could not go in (a read-only document): no stray files.
            for c in &copies {
                let _ = std::fs::remove_file(&c.path);
            }
        } else if let Some(c) = copies.first() {
            self.docs.confirm_toast(&image_paste::saved_toast(&c.name));
        }
    }

    // ---- saving and unsaved changes ----------------------------------------------------------

    /// Saves a document. On a file that changed on disk it asks first, and `after` waits for
    /// the answer. True when the file was written.
    pub(super) fn save_doc(&mut self, id: DocId, overwrite: bool, after: After) -> bool {
        let Some(i) = self.docs.index_of_id(id) else {
            return false;
        };
        let name = self.docs.tabs[i].name();
        self.docs.apply_save_options(i, self.service.as_ref());
        match self.docs.save(i, overwrite) {
            Ok(()) => true,
            Err(SaveFailed::Error(SaveError::ChangedOnDisk)) => {
                self.ask(DialogKind::Overwrite, id, after);
                false
            }
            // A new document: ask where to put it. Cancelling the file dialog cancels `after`.
            Err(SaveFailed::Untitled) => match self.save_as(i, after) {
                SaveAs::Saved => true,
                SaveAs::Cancelled => {
                    self.cancel_pending();
                    false
                }
                // The dialog is open; the answer carries `after` on (see `finish_save_as`).
                SaveAs::Waiting => false,
            },
            Err(SaveFailed::Error(e)) => {
                self.docs.fail_toast(&format!("{name}: {e}"));
                self.cancel_pending();
                false
            }
            Err(SaveFailed::NotSavable) => {
                self.docs.fail_toast(&format!("{name} cannot be saved"));
                self.cancel_pending();
                false
            }
        }
    }

    /// Asks for a file name and writes tab `i` there. Where the dialog blocks (Windows) the answer
    /// is `Saved` or `Cancelled`; elsewhere the dialog runs on a helper thread, the answer is
    /// `Waiting`, and `finish_save_as` carries on with `after` when the result comes back.
    fn save_as(&mut self, i: usize, after: After) -> SaveAs {
        #[cfg(windows)]
        let _ = after;
        let Some(doc) = self.docs.tabs.get(i).filter(|d| d.ready().is_some()) else {
            return SaveAs::Cancelled;
        };
        let current = self.offered_save_name(doc);
        #[cfg(windows)]
        {
            let Some(to) = platform::pick_save(&current) else {
                return SaveAs::Cancelled;
            };
            if self.save_to(i, &to) {
                SaveAs::Saved
            } else {
                SaveAs::Cancelled
            }
        }
        #[cfg(not(windows))]
        {
            if self.dialog_busy {
                return SaveAs::Cancelled;
            }
            let id = doc.id;
            let wake = self.docs.waker();
            self.dialog_busy = true;
            platform::pick_save_async(&current, move |to| {
                wake(Wake::Dialog(Picked::Save { doc: id, to, after }));
            });
            SaveAs::Waiting
        }
    }

    /// The file the Save As dialog opens on: the document's own, or, for one that has no file
    /// yet, its name under its language's extension (`.md` for a note the AI made Markdown,
    /// `.txt` for plain text) in the folder in use.
    pub(super) fn offered_save_name(&self, doc: &Doc) -> PathBuf {
        doc.path.clone().unwrap_or_else(|| {
            let ext = crate::languages::extension_of(doc.ready().and_then(|r| r.language));
            self.start_dir()
                .unwrap_or_default()
                .join(format!("{}.{ext}", doc.name()))
        })
    }

    /// Writes tab `i` to `to`; the toast says why when it fails. True when the file was written.
    fn save_to(&mut self, i: usize, to: &Path) -> bool {
        let dark = self.dark();
        self.docs.apply_save_options(i, self.service.as_ref());
        match self.docs.save_as(i, to, self.service.as_ref(), dark) {
            Ok(()) => {
                self.last_active = None;
                self.ui.tree.refresh();
                true
            }
            Err(SaveFailed::Error(e)) => {
                let name = to.file_name().map_or_else(
                    || to.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.docs.fail_toast(&format!("{name}: {e}"));
                false
            }
            Err(SaveFailed::NotSavable | SaveFailed::Untitled) => {
                self.docs.fail_toast("This file cannot be saved");
                false
            }
        }
    }

    /// A file dialog was answered (off Windows): does what the blocking call's caller did next.
    #[cfg(not(windows))]
    fn dialog_done(&mut self, picked: Picked) {
        self.dialog_busy = false;
        match picked {
            Picked::Files(paths) => {
                for path in paths {
                    self.open(&path);
                }
            }
            Picked::Folder(dir) => {
                if let Some(dir) = dir {
                    self.set_folder(dir);
                }
            }
            Picked::LibraryFile(target, paths) => {
                self.library_found(target, paths.into_iter().next())
            }
            Picked::NoteFile(group, paths) => {
                self.note_file_picked(group, paths.into_iter().next())
            }
            Picked::LibraryFolder(dir) => {
                if let Some(dir) = dir {
                    self.library_dir_picked(dir);
                }
            }
            Picked::ImportFolder(dir) => {
                if let Some(dir) = dir {
                    self.import_folder_picked(dir);
                }
            }
            Picked::MoveReturnFolder(path, dialog, dir) => {
                if let Some(dir) = dir {
                    self.move_return_folder_picked(path, dialog, dir);
                }
            }
            Picked::GroupHome(file, dir) => {
                if let Some(dir) = dir {
                    self.library_group_home_picked(&file, dir);
                }
            }
            Picked::CompareFile(doc, navigation, paths) => {
                if let Some(path) = paths.first() {
                    self.compare_picked(doc, navigation, path);
                }
            }
            Picked::Save { doc, to, after } => {
                let saved = match (to, self.docs.index_of_id(doc)) {
                    (Some(to), Some(i)) => self.save_to(i, &to),
                    _ => false,
                };
                // Carrying on is `request(after)`, as after the Save button; it does nothing for
                // `After::Nothing`. A cancel, a failure or a closed tab cancels the whole flow.
                if saved {
                    self.request(after);
                } else {
                    self.cancel_pending();
                }
            }
        }
    }

    pub(super) fn close_tab(&mut self, index: usize) {
        if let Some(id) = self.docs.tabs.get(index).map(|d| d.id) {
            self.request(After::CloseTab(id));
        }
    }

    /// Does `after`, once no unsaved changes are in its way: while a document it would lose has
    /// some, that document is shown and the user is asked about it.
    pub(super) fn disk_busy(&self) -> bool {
        self.move_busy || self.delete_busy || self.split_job.is_some()
    }

    fn disk_exit_busy(&self) -> bool {
        self.disk_busy() || self.ui.results.replace.busy()
    }

    pub(super) fn resume_disk_exit(&mut self) {
        if self.disk_busy() {
            return;
        }
        self.take_workflow_tabs();
        if self.ai.run.is_some() {
            self.ai_wake();
        }
        #[cfg(target_os = "macos")]
        self.take_clipboard_image();
        if self.history_worker.saves > 0 && !self.history_exit_bypass {
            return;
        }
        if self.disk_exit_busy() {
            return;
        }
        if std::mem::take(&mut self.disk_timed_exit) {
            self.disk_exit = None;
            self.timed_exit();
        } else if let Some(after) = self.disk_exit.take() {
            self.request(after);
        }
    }

    pub(super) fn request(&mut self, after: After) {
        if matches!(after, After::Exit | After::Restart)
            && self.history_exit_waiting
            && self.history_exit_due.is_none()
            && self.history_worker.saves > 0
        {
            self.history_exit_waiting = false;
            self.history_exit_bypass = true;
            self.disk_exit = None;
        }
        if matches!(after, After::Exit | After::Restart) && self.wait_for_history_exit() {
            self.disk_exit = Some(after);
            return;
        }
        if matches!(after, After::Exit | After::Restart) && self.disk_exit_busy() {
            self.disk_exit = Some(after);
            return;
        }
        if self.disk_busy() {
            return;
        }
        if matches!(after, After::Exit | After::Restart) {
            self.dismiss_undo_check();
        }
        // Closing the window keeps unsaved text for the next start instead of asking; a restart is
        // the same close, and the next start is the new version.
        if matches!(after, After::Exit | After::Restart) && self.keep_unsaved() {
            self.perform(after);
            return;
        }
        // A pinned tab closes only once unpinned; closing the others or all passes it by.
        if let After::CloseTab(id) = after
            && self
                .docs
                .index_of_id(id)
                .is_some_and(|i| self.docs.tabs[i].pinned)
        {
            self.docs.set_toast(crate::commands::strings::PINNED);
            self.redraw();
            return;
        }
        let pinned: Vec<DocId> = self
            .docs
            .tabs
            .iter()
            .filter(|d| d.pinned)
            .map(|d| d.id)
            .collect();
        let in_scope = |id: DocId| match after {
            After::CloseTab(t) | After::Reload(t) | After::ReadAs(t, _) => id == t,
            After::CloseOthers(keep) => id != keep && !pinned.contains(&id),
            After::CloseAll => !pinned.contains(&id),
            After::Exit | After::Restart => true,
            After::Nothing => false,
        };
        let next = self
            .docs
            .modified_ids()
            .into_iter()
            .find(|&id| in_scope(id));
        let Some(id) = next else {
            self.perform(after);
            return;
        };
        if let Some(i) = self.docs.index_of_id(id) {
            self.docs.activate(i);
        }
        let kind = if matches!(after, After::Reload(_) | After::ReadAs(..)) {
            DialogKind::Discard
        } else {
            DialogKind::Unsaved
        };
        self.ask(kind, id, after);
    }

    /// Writes the unsaved text of every tab beside the session, for the next start, and the
    /// session that lists it; only then are the backups it no longer lists removed (audit 1
    /// round 5, #4). False when there is no session to come back to, or a text or the session
    /// could not be written: then the user is asked, and the session keeps the list it had.
    fn keep_unsaved(&mut self) -> bool {
        if self.history_exit_bypass {
            return false;
        }
        let Some(dir) = self.backup_dir() else {
            return false;
        };
        match self.docs.write_backups(&dir) {
            Ok(list) => {
                let before = std::mem::replace(&mut self.session.unsaved, list);
                if !self.save_session() {
                    eprintln!(
                        "mdedit: could not keep the unsaved text: the session was not written"
                    );
                    self.session.unsaved = before;
                    return false;
                }
                crate::docs::Docs::drop_stale_backups(&dir, &self.session.unsaved);
                true
            }
            Err(e) => {
                eprintln!("mdedit: could not keep the unsaved text: {e}");
                false
            }
        }
    }

    /// Opens a question about document `id`; `after` goes on when it is answered.
    pub(super) fn ask(&mut self, kind: DialogKind, id: DocId, after: After) {
        let subject = self
            .docs
            .index_of_id(id)
            .map(|i| self.docs.tabs[i].name())
            .unwrap_or_default();
        self.open_dialog(kind);
        if let Some(d) = self.ui.dialog.as_mut() {
            d.subject = subject;
        }
        self.ui.pending = Some(Pending { doc: id, after });
        self.redraw();
    }

    /// The stale-tab bar's buttons: close the tabs it offers (those still open, unpinned, not
    /// showing and unchanged since), keep them for another week of use, or ask at the next start.
    pub(super) fn stale_bar(&mut self, hit: Hit) {
        match hit {
            Hit::StaleClose => {
                let offered = std::mem::take(&mut self.docs.stale);
                let service = self.service.as_ref();
                for id in offered.into_iter().rev() {
                    let active = self.docs.active_doc().map(|d| d.id);
                    if let Some(i) = self.docs.index_of_id(id)
                        && let d = &self.docs.tabs[i]
                        && !d.pinned
                        && !d.modified()
                        && Some(id) != active
                    {
                        self.docs.close(i, service);
                    }
                }
            }
            Hit::StaleKeep => self.docs.keep_stale(),
            _ => self.docs.stale.clear(),
        }
        self.relayout_areas();
        self.full = true;
        self.redraw();
    }

    /// The rename bar's buttons: give the file the `.md` name it offers (refused, with a
    /// message, when that name is taken), or keep the name. Either way the bar goes.
    pub(super) fn rename_bar(&mut self, hit: Hit) {
        if hit == Hit::RenameGo
            && let Some((_, to)) = self.docs.rename_bar()
            && let Some(i) = self.docs.active()
        {
            let dark = self.dark();
            let name = to
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let from = self.docs.tabs[i].path.clone();
            match self.docs.rename(i, &to, self.service.as_ref(), dark) {
                Ok(()) => {
                    // Find in files' rows for the file lead to its new name.
                    if let (Some(from), Some(now)) = (from, self.docs.tabs[i].path.clone()) {
                        self.ui.results.renamed(&from, &now);
                    }
                    self.docs.confirm_toast(&format!("Renamed to {name}."));
                }
                Err(e) => self.docs.set_toast(&e),
            }
        }
        self.docs.rename_offer = None;
        self.relayout_areas();
        self.full = true;
        self.redraw();
    }

    fn perform(&mut self, after: After) {
        if matches!(after, After::Exit | After::Restart)
            && (self.wait_for_history_exit() || self.disk_exit_busy())
        {
            self.disk_exit = Some(after);
            return;
        }
        if matches!(after, After::Exit | After::Restart)
            && !self.history_exit_bypass
            && let Some(why) = self.library_opens_closing()
        {
            self.cancel_pending();
            self.preview_cancel_picture();
            self.picture_close();
            self.docs
                .fail_toast(&format!("The last note opens could not be kept: {why}"));
            self.redraw();
            return;
        }
        if matches!(after, After::Exit | After::Restart)
            && !self.history_exit_bypass
            && let Some(error) = self.task_rewrite_closing()
        {
            self.cancel_pending();
            self.preview_cancel_picture();
            self.picture_close();
            self.docs
                .fail_toast(&format!("The run record could not be updated: {error}"));
            self.redraw();
            return;
        }
        let service = self.service.as_ref();
        let index = |docs: &Docs, id: DocId| docs.index_of_id(id);
        match after {
            After::Nothing => {}
            After::CloseTab(id) => {
                if let Some(i) = index(&self.docs, id) {
                    self.docs.close(i, service);
                }
                // "Show what is sent"'s tab closed: its window comes back.
                self.task_sent_tab_closed();
            }
            After::CloseOthers(id) => {
                if let Some(i) = index(&self.docs, id) {
                    self.docs.close_others(i, service);
                }
                self.task_sent_tab_closed();
            }
            After::CloseAll => {
                self.docs.close_all(service);
                self.task_sent_tab_closed();
            }
            After::Exit => self.exit = true,
            After::Restart => {
                // The file is looked at again now: it must still be there to be started.
                self.restart = self.docs.updates.relaunch_target().map(Path::to_path_buf);
                self.exit = true;
            }
            After::Reload(id) | After::ReadAs(id, _) => {
                if let Some(i) = index(&self.docs, id)
                    && !matches!(self.docs.tabs[i].state, DocState::Pending)
                {
                    if let After::ReadAs(_, encoding) = after {
                        self.docs.tabs[i].forced = encoding;
                    }
                    self.docs.start_load(i);
                }
                self.ui.tree.refresh();
            }
        }
        self.redraw();
    }

    /// The end of a timed run (`--exit-after-ms`, `--type-steps`, `--scroll-steps`): as the user's
    /// own exit, unsaved text kept, when the run keeps a session; else straight out, nothing to keep
    /// (audit 2: these exits skipped keeping the text and then removed its recovery copies).
    fn wait_for_history_exit(&mut self) -> bool {
        if self.history_worker.saves == 0 || self.history_exit_bypass {
            return false;
        }
        if !self.history_exit_waiting {
            self.history_exit_waiting = true;
            self.history_exit_due = Some(Instant::now() + Duration::from_secs(4));
            self.docs
                .set_toast("Finishing saved instruction changes before exit…");
            self.redraw();
        }
        true
    }

    fn history_exit_tick(&mut self, now: Instant) -> Option<Instant> {
        let due = self.history_exit_due?;
        if now < due {
            return Some(due);
        }
        self.history_exit_due = None;
        if self.history_worker.saves == 0 {
            return None;
        }
        if self.disk_timed_exit {
            self.history_exit_bypass = true;
            self.history_exit_waiting = false;
            eprintln!("mdedit: saved instruction changes may be unfinished after timed exit");
            self.resume_disk_exit();
        } else {
            self.docs.set_toast(HISTORY_EXIT_CHOICE);
            self.redraw();
        }
        None
    }

    pub(super) fn timed_exit(&mut self) {
        if self.wait_for_history_exit() {
            self.disk_timed_exit = true;
            return;
        }
        if self.disk_exit_busy() {
            self.disk_timed_exit = true;
            return;
        }
        self.dismiss_undo_check();
        if !self.history_exit_bypass
            && let Some(error) = self.task_rewrite_closing()
        {
            eprintln!("mdedit: the run record could not be updated: {error}");
        }
        if self.save && self.session_path.is_some() {
            self.request(After::Exit);
        } else {
            self.exit = true;
        }
    }

    /// The answer to the question dialog: button `n`, the first being its default.
    pub(super) fn answer(&mut self, n: usize) {
        let kind = self.ui.dialog.as_ref().map(|d| d.kind);
        // The library's own question is about a section, not a document.
        if kind == Some(DialogKind::LibraryRemove) {
            self.library_remove_answer(n);
            return;
        }
        if kind == Some(DialogKind::LibraryDelete) {
            self.library_delete_answer(n);
            return;
        }
        let Some(p) = self.ui.pending.take() else {
            self.close_dialog();
            return;
        };
        self.close_dialog();
        match (kind, n) {
            (Some(DialogKind::Unsaved), 0) => {
                if self.save_doc(p.doc, false, p.after) {
                    self.request(p.after);
                }
            }
            (Some(DialogKind::Unsaved), 1) => {
                if let Some(i) = self.docs.index_of_id(p.doc) {
                    self.docs.tabs[i].discard = true;
                }
                self.request(p.after);
            }
            (Some(DialogKind::Overwrite), 0) => {
                if self.save_doc(p.doc, true, p.after) {
                    self.request(p.after);
                }
            }
            (Some(DialogKind::Discard), 0) => self.perform(p.after),
            _ => self.cancel_pending(),
        }
    }

    /// The question was cancelled: nothing closes, and changes given up on the way count again.
    fn cancel_pending(&mut self) {
        self.history_exit_bypass = false;
        self.ui.pending = None;
        for d in &mut self.docs.tabs {
            d.discard = false;
        }
    }

    pub(super) fn tab_command(&mut self, id: C, index: usize) {
        let Some((doc, path)) = self.docs.tabs.get(index).map(|d| (d.id, d.path.clone())) else {
            return;
        };
        match id {
            C::CompareOther
            | C::CompareFile
            | C::CompareSaved
            | C::ShowInOtherPane
            | C::PreviewInViewer
            | C::PreviewSideBySide
            | C::PreviewPane
            | C::ShowInLibrary
            | C::VisualEdit => {
                self.docs.activate(index);
                self.command(id);
            }
            C::AiTaskThisFile => match path {
                Some(p) => self.task_open_on_file(p),
                None => self
                    .docs
                    .set_toast("AI task on this file\u{2026} needs a file on disk: save it first."),
            },
            C::CloseTab => self.request(After::CloseTab(doc)),
            C::CloseOtherTabs => self.request(After::CloseOthers(doc)),
            C::CloseAllTabs => self.request(After::CloseAll),
            C::PinTab => {
                let on = !self.docs.tabs[index].pinned;
                self.docs.set_pinned(index, on);
            }
            C::CopyFilePath => {
                if let Some(path) = path
                    && platform::set_clipboard_text(&path.display().to_string())
                {
                    self.docs.confirm_toast("File path copied");
                }
            }
            C::ShowInFileManager => {
                if let Some(path) = path {
                    platform::reveal_in_file_manager(&path);
                }
            }
            other => self.command(other),
        }
    }

    /// Where a popup hangs: below its bar button, or below "⋯" when the button is hidden.
    pub(super) fn popup_anchor(&self, kind: PopupKind) -> (f32, f32, bool) {
        // The bar's menus hang flush from their buttons, which they are joined to as a tab
        // (`hang_from_bar`); the format bar's Markdown menu 4 px below its button.
        let flush = |r: Rect, right: bool| (if right { r.right() } else { r.x }, r.bottom(), right);
        let below =
            |r: Rect, right: bool| (if right { r.right() } else { r.x }, r.bottom() + 4.0, right);
        match kind {
            PopupKind::Recent => {
                if let Some(r) = self.hit_rect(Hit::Bar(BarItem::Recent)) {
                    return flush(r, false);
                }
                if let Some(r) = self.hit_rect(Hit::Bar(BarItem::More)) {
                    return below(r, true);
                }
            }
            PopupKind::Main => {
                if let Some(r) = self.hit_rect(Hit::Bar(BarItem::More)) {
                    return flush(r, true);
                }
            }
            // Under their bar buttons, from the button's left edge.
            PopupKind::Preview => {
                if let Some(r) = self.hit_rect(Hit::Bar(BarItem::Preview)) {
                    return flush(r, false);
                }
            }
            PopupKind::Ai => {
                if let Some(r) = self.hit_rect(Hit::Bar(BarItem::AiEdit)) {
                    return flush(r, false);
                }
            }
            PopupKind::Markdown => {
                if let Some(r) = self.hit_rect(Hit::FormatMore) {
                    return below(r, true);
                }
            }
            // Above their field: the menu is moved up to fit in the window.
            PopupKind::Eol | PopupKind::Encoding => {
                let hit = if kind == PopupKind::Eol {
                    Hit::StatusEol
                } else {
                    Hit::StatusEncoding
                };
                if let Some(r) = self.hit_rect(hit) {
                    return (r.right(), r.y - 4.0, true);
                }
            }
            _ => {}
        }
        let (w, _) = self.logical();
        (w - 8.0, self.areas.text.y + 4.0, true)
    }

    pub(super) fn open_popup(&mut self, kind: PopupKind) {
        if kind == PopupKind::Ai && self.ui.popup_kind() != Some(kind) {
            self.refresh_ai_prompts();
        }
        self.open_popup_cached(kind);
    }

    pub(super) fn open_popup_cached(&mut self, kind: PopupKind) {
        if self.ui.popup_kind() == Some(kind) {
            self.ui.popup = None;
            return;
        }
        // The menus show whether a preview runs: a viewer closed meanwhile is found out.
        self.docs.links.check(Instant::now());
        // From the main menu, Recent replaces it in place.
        let (x, y, right) = match (&self.ui.popup, kind) {
            (Some(p), PopupKind::Recent | PopupKind::View | PopupKind::Macro)
                if p.kind == PopupKind::Main =>
            {
                let r = p.root().rect();
                (r.right(), r.y, true)
            }
            _ => self.popup_anchor(kind),
        };
        let Some(mut menu) = self.build_menu(kind, x, y, right) else {
            return;
        };
        if let Some(tab) = self.hang_from_bar(kind, (x, y)) {
            menu = menu.around(tab);
        }
        let mut popup = self.make_popup(kind, menu);
        // The row a click on AI edit or the main menu remembered goes into the menu it opens,
        // and lives only as long as that menu.
        let row = self.ui.library.menu_row.take();
        if !self.ui.keyboard && matches!(kind, PopupKind::Ai | PopupKind::Main) {
            popup.library_row = row;
        }
        self.show_popup(popup);
        self.ui.hide_tip();
    }

    /// Opens `popup`, tied to the document it acts on (`popup_doc`).
    pub(super) fn show_popup(&mut self, mut popup: Popup) {
        popup.doc = self.popup_doc(popup.kind);
        self.ui.popup = Some(popup);
    }

    /// The document a menu of `kind` acts on: a tab's menu its tab's, the text's menus and the
    /// status strip's the active document's; None for the menus that act on no one document.
    fn popup_doc(&self, kind: PopupKind) -> Option<mdedit_highlight::DocId> {
        match kind {
            PopupKind::Tab(i) => self.docs.tabs.get(i).map(|d| d.id),
            PopupKind::Text
            | PopupKind::Lines
            | PopupKind::Convert
            | PopupKind::Markdown
            | PopupKind::Table
            | PopupKind::Complete
            | PopupKind::Ai
            | PopupKind::Eol
            | PopupKind::Encoding => self.docs.active_doc().map(|d| d.id),
            _ => None,
        }
    }

    /// Closes the open menu, if any, with the row it remembered.
    pub(super) fn close_popup(&mut self) {
        if let Some(popup) = self.ui.popup.take() {
            if matches!(popup.kind, PopupKind::LibraryRow(_)) {
                self.cancel_workflow_read(super::disk_scan::ReadLane::LibraryMenu);
            }
            self.ui.library.menu_row = None;
            self.redraw();
        }
    }

    /// A text or tab menu whose document is no longer the one it would act on closes: its tab
    /// was closed or moved, or another tab became the active one under it (a held press let go
    /// on a tab's close button, a file dropped or handed over). Paste chosen there would edit
    /// another document (the review of #49, F1). Asked after every event.
    pub(super) fn popup_keeps_its_doc(&mut self) {
        let gone = self
            .ui
            .popup
            .as_ref()
            .is_some_and(|p| p.doc.is_some() && self.popup_doc(p.kind) != p.doc);
        if gone {
            self.close_popup();
        }
    }

    /// The bar button a menu of `kind` opened at `at` hangs from, to be its tab: the menu is
    /// placed by it (`Menu::around`, which keeps the menu's edge on the button's after rounding,
    /// so the two join). None for a menu opened elsewhere (Recent in the main menu's place).
    fn hang_from_bar(&self, kind: PopupKind, at: (f32, f32)) -> Option<Rect> {
        let tab = crate::chrome::bar_tab(&self.docs, kind, |hit| self.hit_rect(hit))?.rect;
        let from_it = (at.1 - tab.bottom()).abs() < 0.5
            && ((at.0 - tab.x).abs() < 0.5 || (at.0 - tab.right()).abs() < 0.5);
        from_it.then_some(tab)
    }

    pub(super) fn make_popup(
        &mut self,
        kind: PopupKind,
        menu: mdshared_ui::menu::Menu<Act>,
    ) -> Popup {
        use mdshared_ui::menu::MarkedItem;
        use mdshared_ui::submenu::MarkedNode;
        if !menu.items.iter().any(|i| i.id.submenu().is_some()) {
            return Popup::with_cues(kind, menu, self.ui.keyboard);
        }
        // A submenu's rows keep their kind: "Delete saved macros…" stays a danger row.
        let marked = |sub: &mdshared_ui::menu::Menu<Act>, j: usize| -> MarkedItem<Act> {
            let item = sub.items[j].clone();
            if sub.is_heading(j) {
                item.heading()
            } else if sub.is_danger(j) {
                item.danger()
            } else {
                item.into()
            }
        };
        let nodes = menu
            .items
            .iter()
            .map(|item| {
                let children: Vec<_> = item
                    .id
                    .submenu()
                    .and_then(|kind| self.build_menu(kind, 0.0, 0.0, false))
                    .map(|sub| {
                        (0..sub.items.len())
                            .map(|j| MarkedNode::new(marked(&sub, j)))
                            .collect()
                    })
                    .unwrap_or_default();
                let opens = !children.is_empty();
                (MarkedNode::submenu(item.clone(), children), opens)
            })
            .collect();
        Popup::cascade_marked(kind, menu, nodes, self.ui.keyboard)
    }

    fn build_menu(
        &mut self,
        kind: PopupKind,
        x: f32,
        y: f32,
        right: bool,
    ) -> Option<mdshared_ui::menu::Menu<Act>> {
        Some(match kind {
            PopupKind::Main => overlays::main_menu(&self.docs, x, y),
            PopupKind::Recent => overlays::recent_menu(&self.docs, x, y, right),
            PopupKind::View => overlays::view_menu(&self.docs, &self.ui, x, y, right),
            PopupKind::Macro => {
                let recording = self.macros.recording.is_some();
                let any = !self.macros.last().is_empty();
                let names: Vec<String> =
                    self.macros.saved().iter().map(|n| n.name.clone()).collect();
                overlays::macro_menu(recording, any, &names, x, y, right)
            }
            PopupKind::Library => {
                let has_file = self.docs.active_doc().is_some_and(|d| d.path.is_some());
                overlays::library_menu(has_file, x, y, right)
            }
            PopupKind::Lines => overlays::lines_menu(&self.docs, x, y, right),
            PopupKind::Convert => overlays::convert_menu(&self.docs, x, y, right),
            PopupKind::Markdown => overlays::markdown_menu(&self.docs, x, y, right),
            PopupKind::Table => overlays::table_menu(&self.docs, x, y, right),
            PopupKind::Ai => overlays::ai_menu(&self.docs, x, y, right),
            PopupKind::Preview => overlays::preview_menu(&self.docs, x, y, right),
            PopupKind::Eol => status::eol_menu(&self.docs, x, y),
            PopupKind::Encoding => status::encoding_menu(&self.docs, x, y),
            _ => return None,
        })
    }

    /// Opens `sub` as a cascade beside the open menu, which stays. With `keys` its first item
    /// is lit, since the keyboard opened it; the pointer lights its own.
    pub(super) fn open_sub(&mut self, _parent: PopupKind, sub: PopupKind, keys: bool) {
        self.with_popup_transition(|p| {
            if keys {
                p.show_cues();
            }
            p.open_sub(sub, keys);
        });
        self.ui.hide_tip();
        self.redraw();
    }

    /// Shared owns the path and dwell, but its nodes are a snapshot from when the root opened.
    /// List a newly opened child from live state before it can be drawn or used.
    pub(super) fn with_popup_transition<R>(
        &mut self,
        change: impl FnOnce(&mut Popup) -> R,
    ) -> Option<R> {
        let p = self.ui.popup.as_mut()?;
        let before = p.sub_serial();
        let result = change(p);
        if p.sub_serial() != before
            && let Some(kind) = p.sub_kind()
            && let Some(menu) = self.build_menu(kind, 0.0, 0.0, false)
            && let Some(sub) = self.ui.popup.as_mut().and_then(Popup::sub_mut)
        {
            let with_keys = sub.hover.take().is_some();
            sub.items = menu.items;
            if with_keys {
                sub.step(true);
            }
        }
        Some(result)
    }

    /// An item of a menu was chosen, by click or key: a menu item opens its submenu and leaves
    /// the cascade up, anything else closes the menus and runs.
    pub(super) fn choose(&mut self, act: Act, keys: bool) {
        if let Some(sub) = act.submenu() {
            if let Some(kind) = self.ui.popup_kind() {
                self.open_sub(kind, sub, keys);
            }
            return;
        }
        // "AI task…" chosen from the menu a press on the bar opened works on the row the Notes
        // pane's keyboard was on before that press; any other choice forgets the row.
        // The row is found by what it is: the rows may have been made again since (F25).
        let row = self
            .ui
            .popup
            .as_ref()
            .and_then(|p| p.library_row.as_ref())
            .and_then(|id| self.ui.library.find(id));
        self.ui.library.menu_row = None;
        self.ui.popup = None;
        if matches!(act, Act::Cmd(C::AiTaskFiles))
            && let Some(i) = row.filter(|&i| self.library_row_has_notes(i))
        {
            self.task_from_library(i);
            return;
        }
        self.act(act);
    }

    fn close_results(&mut self) {
        self.dismiss_undo_check();
        self.ui.results.close();
    }

    pub(super) fn select_run(&mut self, index: usize) {
        if self.ui.runs.sel != index {
            self.dismiss_undo_check();
            self.ui.runs.sel = index;
            self.runs_generation = self.runs_generation.wrapping_add(1);
        }
    }

    pub(super) fn open_dialog(&mut self, kind: DialogKind) {
        self.dismiss_undo_check();
        self.end_held();
        self.picture_close();
        if kind != DialogKind::RunUndo {
            self.ui.runs.asked = None;
            self.ui.runs.recovery = None;
            self.ui.runs.move_review = None;
        }
        self.ui.popup = None;
        self.ui.hide_tip();
        self.ui.find_focused = false;
        self.ui.dialog = Some(Dialog::new(kind));
        self.ui.dlg_hover_row = None;
    }

    pub(super) fn close_dialog(&mut self) {
        self.cancel_workflow_read(super::disk_scan::ReadLane::Runs);
        self.dismiss_undo_check();
        // Closed without an answer (Escape, a click beside it): the question is cancelled.
        if self.ui.pending.is_some() {
            self.cancel_pending();
        }
        // A confirmation closed without "Replace": nothing was written, the plan is dropped.
        if self
            .ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.kind == DialogKind::ReplaceFiles)
        {
            self.ui.results.replace.confirm = None;
        }
        self.ui.runs.asked = None;
        self.ui.runs.recovery = None;
        self.ui.runs.move_review = None;
        self.ui.dialog = None;
        self.ui.library.removing = None;
        self.ui.library.deleting = None;
        self.ui.pressed = None;
        self.ui.dlg_hover_row = None;
        self.ui.hover = None;
        self.redraw();
    }

    pub(super) fn start_dir(&self) -> Option<PathBuf> {
        self.docs
            .active_doc()
            .and_then(|d| d.path.as_deref()?.parent().map(Path::to_path_buf))
            .or_else(|| self.docs.folder.clone())
    }

    pub(super) fn set_folder(&mut self, dir: PathBuf) {
        let dir = canonical_or_absolute(&dir);
        self.docs.folder = Some(dir.clone());
        // What was searched, and any replacement's report, belonged to the old folder.
        if !self.ui.results.replace.busy() {
            self.ui.results.replace.clear();
        }
        self.ui.tree.set_root(Some(dir));
        self.ui.panes.files_scroll = 0.0;
        self.last_active = None;
        self.pending_files_reveal = None;
        self.library_read_abandon();
        self.ui.set_pane_face(PaneFace::Files);
    }

    pub(super) fn set_theme(&mut self, choice: ThemeChoice) {
        self.docs.theme = choice;
        self.theme_from_args = false;
    }

    pub(super) fn command(&mut self, id: C) {
        if self.disk_busy() && id != C::Exit {
            return;
        }
        // The find box has the keyboard: these are not for the document.
        let edits = matches!(
            id,
            C::Undo
                | C::Redo
                | C::Cut
                | C::Paste
                | C::PastePlain
                | C::SelectNextOccurrence
                | C::DuplicateLine
                | C::MoveLineUp
                | C::MoveLineDown
                | C::DeleteLine
                | C::CutBookmarkedLines
                | C::DeleteBookmarkedLines
                | C::ToggleComment
                | C::UpperCase
                | C::LowerCase
                | C::TrimTrailing
                | C::TabsToSpaces
                | C::SortLines
                | C::SortLinesDescending
                | C::SortLinesIgnoreCase
                | C::ReverseLines
                | C::UniqueLines
                | C::JoinLines
                | C::MdBold
                | C::MdItalic
                | C::MdCode
                | C::MdStrike
                | C::MdHeading
                | C::MdLink
                | C::MdTable
                | C::MdHeading1
                | C::MdHeading2
                | C::MdHeading3
                | C::MdBulletList
                | C::MdNumberedList
                | C::MdTaskList
                | C::MdQuote
                | C::MdAlert
                | C::MdCodeBlock
                | C::MdMath
                | C::MdMathBlock
                | C::MdDiagram
                | C::MdDetails
                | C::MdRule
                | C::MdFootnote
                | C::MdImage
                | C::MdRowBelow
                | C::MdRowAbove
                | C::MdDeleteRow
                | C::MdColumnRight
                | C::MdColumnLeft
                | C::MdDeleteColumn
                | C::MdMoveColumnLeft
                | C::MdMoveColumnRight
                | C::MdMoveRowUp
                | C::MdMoveRowDown
                | C::MdSortColumn
        );
        // Visual editing with no block open: the text has no caret on screen, so nothing edits it.
        let hidden = self.visual_on() && self.visual_block().is_none();
        if (self.ui.find_focused || hidden) && edits {
            return;
        }
        // A command ends the run of typing that one Undo takes back.
        if !matches!(id, C::Undo | C::Redo) {
            self.docs.seal();
        }
        match id {
            C::NewFile => {
                self.docs.new_untitled();
                self.ui.find_focused = false;
                self.caret_reset();
            }
            #[cfg(windows)]
            C::OpenFiles => {
                for path in platform::pick_files(self.start_dir().as_deref()) {
                    self.open(&path);
                }
            }
            #[cfg(not(windows))]
            C::OpenFiles => {
                if !self.dialog_busy {
                    self.dialog_busy = true;
                    let wake = self.docs.waker();
                    platform::pick_files_async(self.start_dir().as_deref(), move |files| {
                        wake(Wake::Dialog(Picked::Files(files)));
                    });
                }
            }
            #[cfg(windows)]
            C::OpenFolder => {
                let start = self.docs.folder.clone().or_else(|| self.start_dir());
                if let Some(dir) = platform::pick_folder(start.as_deref()) {
                    self.set_folder(dir);
                }
            }
            #[cfg(not(windows))]
            C::OpenFolder => {
                if !self.dialog_busy {
                    self.dialog_busy = true;
                    let start = self.docs.folder.clone().or_else(|| self.start_dir());
                    let wake = self.docs.waker();
                    platform::pick_folder_async(start.as_deref(), move |dir| {
                        wake(Wake::Dialog(Picked::Folder(dir)));
                    });
                }
            }
            C::Save => {
                if let Some(doc) = self.docs.active_doc().filter(|d| d.ready().is_some()) {
                    let id = doc.id;
                    self.save_doc(id, false, After::Nothing);
                }
            }
            C::SaveAs => {
                if let Some(i) = self.docs.active() {
                    self.save_as(i, After::Nothing);
                }
            }
            C::Reload => match self.docs.active_doc().map(|d| (d.id, d.modified())) {
                // A new document has no file to read again.
                Some(_) if self.docs.active_doc().is_some_and(|d| d.path.is_none()) => {}
                Some((id, true)) => self.request(After::Reload(id)),
                _ => {
                    self.docs.reload_active();
                    self.ui.tree.refresh();
                }
            },
            C::OpenRecent => self.open_popup(PopupKind::Recent),
            C::ManageRecent => self.open_dialog(DialogKind::Recent),
            C::ClearRecent => self.docs.recents.clear(),
            C::CloseTab => {
                if let Some(i) = self.docs.active() {
                    self.close_tab(i);
                }
            }
            C::CloseAllTabs => self.request(After::CloseAll),
            C::Exit => self.request(After::Exit),
            C::Undo => {
                self.edit(EditOp::Undo);
            }
            C::Redo => {
                self.edit(EditOp::Redo);
            }
            // The page cannot be cut: Cut does nothing while it has the keyboard.
            C::Cut if self.preview_focused() => {}
            C::Cut => {
                if self.copy() {
                    self.edit(EditOp::Insert(""));
                }
            }
            C::Copy => {
                if self.preview_focused() {
                    if let Some(pane) = self.preview.as_mut() {
                        pane.copy();
                    }
                } else {
                    self.copy();
                }
            }
            C::Paste => self.paste(),
            C::PastePlain => {
                if let Some(text) = clipboard::text() {
                    self.paste_clip(Clip::text(text), true);
                }
            }
            C::DuplicateLine => {
                self.edit(EditOp::DuplicateLines);
            }
            C::MoveLineUp => {
                self.edit(EditOp::MoveLines(false));
            }
            C::MoveLineDown => {
                self.edit(EditOp::MoveLines(true));
            }
            C::DeleteLine => {
                self.edit(EditOp::DeleteLines);
            }
            C::ToggleComment => {
                self.edit(EditOp::ToggleComment);
            }
            C::UpperCase => {
                self.edit(EditOp::Case(true));
            }
            C::LowerCase => {
                self.edit(EditOp::Case(false));
            }
            C::SortLines => {
                self.edit(EditOp::SortLines(lines::SortOrder::Ascending));
            }
            C::SortLinesDescending => {
                self.edit(EditOp::SortLines(lines::SortOrder::Descending));
            }
            C::SortLinesIgnoreCase => {
                self.edit(EditOp::SortLines(lines::SortOrder::IgnoreCase));
            }
            C::ReverseLines => {
                self.edit(EditOp::ReverseLines);
            }
            C::UniqueLines => {
                self.edit(EditOp::UniqueLines);
            }
            C::JoinLines => {
                self.edit(EditOp::JoinLines);
            }
            C::MdBold => {
                self.edit(EditOp::MdWrap("**"));
            }
            C::MdItalic => {
                self.edit(EditOp::MdWrap("*"));
            }
            C::MdCode => {
                self.edit(EditOp::MdWrap("`"));
            }
            C::MdStrike => {
                self.edit(EditOp::MdWrap("~~"));
            }
            C::MdHeading => {
                self.edit(EditOp::MdHeading);
            }
            C::MdLink => {
                self.edit(EditOp::MdLink);
            }
            C::MdTable => {
                self.edit(EditOp::MdTable);
            }
            C::MdHeading1 | C::MdHeading2 | C::MdHeading3 => {
                let level = match id {
                    C::MdHeading1 => 1,
                    C::MdHeading2 => 2,
                    _ => 3,
                };
                self.edit(EditOp::MdHeadingLevel(level));
            }
            C::MdBulletList => {
                self.edit(EditOp::MdList(ListKind::Bullet));
            }
            C::MdNumberedList => {
                self.edit(EditOp::MdList(ListKind::Numbered));
            }
            C::MdTaskList => {
                self.edit(EditOp::MdList(ListKind::Task));
            }
            C::MdQuote => {
                self.edit(EditOp::MdQuote);
            }
            C::MdAlert => {
                self.edit(EditOp::MdAlert);
            }
            C::MdCodeBlock => {
                self.edit(EditOp::MdFence(Fence::Code));
            }
            C::MdMath => {
                self.edit(EditOp::MdWrap("$"));
            }
            C::MdMathBlock => {
                self.edit(EditOp::MdFence(Fence::Math));
            }
            C::MdDiagram => {
                self.edit(EditOp::MdFence(Fence::Diagram));
            }
            C::MdDetails => {
                self.edit(EditOp::MdFence(Fence::Details));
            }
            C::MdRule => {
                self.edit(EditOp::MdRule);
            }
            C::MdFootnote => {
                self.edit(EditOp::MdFootnote);
            }
            C::MdImage => {
                self.edit(EditOp::MdImage);
            }
            C::MdRowBelow => {
                self.edit(EditOp::MdTableOp(TableOp::RowBelow));
            }
            C::MdRowAbove => {
                self.edit(EditOp::MdTableOp(TableOp::RowAbove));
            }
            C::MdDeleteRow => {
                self.edit(EditOp::MdTableOp(TableOp::DeleteRow));
            }
            C::MdColumnRight => {
                self.edit(EditOp::MdTableOp(TableOp::ColumnRight));
            }
            C::MdColumnLeft => {
                self.edit(EditOp::MdTableOp(TableOp::ColumnLeft));
            }
            C::MdDeleteColumn => {
                self.edit(EditOp::MdTableOp(TableOp::DeleteColumn));
            }
            C::MdMoveColumnLeft => {
                self.edit(EditOp::MdTableOp(TableOp::MoveColumnLeft));
            }
            C::MdMoveColumnRight => {
                self.edit(EditOp::MdTableOp(TableOp::MoveColumnRight));
            }
            C::MdMoveRowUp => {
                self.edit(EditOp::MdTableOp(TableOp::MoveRowUp));
            }
            C::MdMoveRowDown => {
                self.edit(EditOp::MdTableOp(TableOp::MoveRowDown));
            }
            C::MdSortColumn => {
                self.edit(EditOp::MdTableOp(TableOp::SortColumn));
            }
            C::TrimTrailing => {
                self.edit(EditOp::TrimTrailing);
            }
            C::TabsToSpaces => {
                self.edit(EditOp::TabsToSpaces);
            }
            C::SelectAll if self.preview_focused() => {
                if let Some(pane) = self.preview.as_mut() {
                    pane.select_all();
                }
            }
            C::SelectAll if self.visual_on() => self.visual_select_all(),
            C::SelectAll => {
                if let Some(r) = self.docs.active_ready_mut() {
                    r.view.extra.clear();
                    r.view.sel = mdedit_core::selection::select_all(&r.buffer);
                }
            }
            C::SelectNextOccurrence => {
                let found = self
                    .docs
                    .active_ready_mut()
                    .is_some_and(|r| r.select_next());
                if !found {
                    self.docs.set_toast(strings::NO_NEXT_OCCURRENCE);
                }
                self.caret_reset();
            }
            C::Find => {
                self.ui.focus_field(BarField::Find);
                self.ui.find.select_all();
                self.caret_reset();
            }
            C::Replace => {
                // A selection over several lines is what Replace is limited to, until the
                // strip closes.
                self.docs.capture_replace_scope(self.ui.replace_open);
                // With a query already there, the next thing to type is what replaces it.
                self.ui.replace_open = true;
                self.ui.focus_field(if self.ui.find.is_empty() {
                    BarField::Find
                } else {
                    BarField::Replace
                });
                self.ui.field_mut().select_all();
                self.caret_reset();
            }
            C::ReplaceNext | C::ReplaceAll => {
                let with = self.ui.replace.text().to_string();
                self.remember_find();
                self.ui.replace_recall.push(&with);
                if id == C::ReplaceAll {
                    self.edit(EditOp::ReplaceAll(&with));
                } else {
                    // The selected match is replaced, then the next one is selected; with no
                    // match selected this only goes to the next.
                    self.edit(EditOp::ReplaceOne(&with));
                    self.docs.find_step_scoped(true);
                }
            }
            C::FindInFiles | C::FindInTabs => {
                if id == C::FindInFiles {
                    self.find_in_files();
                } else {
                    self.find_in_tabs();
                }
                // The answer is what the key was for: the panel takes the keyboard, unless the
                // search could not start and the find box was asked for its text instead.
                if self.ui.results.open && !self.ui.find_focused {
                    self.focus_results();
                }
            }
            C::FocusResults => self.focus_results(),
            C::NextResult | C::PreviousResult => match self.ui.results.step(id == C::NextResult) {
                Some(row) => self.go_to_result(row),
                None => self.docs.set_toast(strings::NO_RESULTS),
            },
            C::CloseResults => self.close_results(),
            C::FindNext | C::FindPrevious => {
                let empty = self
                    .docs
                    .active_ready()
                    .is_none_or(|r| r.find.text.is_empty());
                if empty {
                    self.command(C::Find);
                } else {
                    self.remember_find();
                    self.docs.find_step_scoped(id == C::FindNext);
                }
            }
            C::ClearSearch => {
                self.ui.find.clear();
                self.docs.find_clear();
            }
            C::Theme => {
                let next = match self.docs.theme {
                    ThemeChoice::System => ThemeChoice::Light,
                    ThemeChoice::Light => ThemeChoice::Dark,
                    ThemeChoice::Dark => ThemeChoice::System,
                };
                self.set_theme(next);
            }
            C::ThemeSystem => self.set_theme(ThemeChoice::System),
            C::ThemeLight => self.set_theme(ThemeChoice::Light),
            C::ThemeDark => self.set_theme(ThemeChoice::Dark),
            // The left pane shows the Files tree, the function list or the notes library: each
            // command shows its own, and hides the pane when that is what shows.
            C::ToggleFiles | C::ToggleOutline | C::ToggleLibraryPane => {
                let face = match id {
                    C::ToggleOutline => PaneFace::Functions,
                    C::ToggleLibraryPane => PaneFace::Notes,
                    _ => PaneFace::Files,
                };
                if self.ui.panes.files && self.ui.pane_face() == face {
                    self.library_read_abandon();
                    self.ui.hide_pane();
                } else {
                    self.show_pane_face(face);
                }
            }
            C::CommandPalette => {
                if self.palette_open() {
                    self.close_palette();
                } else {
                    self.open_palette("");
                }
            }
            C::CompareOther => self.compare_other(),
            C::CompareFile => self.compare_file(),
            C::CompareSaved => self.compare_saved(),
            C::StopCompare => self.compare_stop(),
            C::NextDifference => self.compare_jump(true),
            C::PreviousDifference => self.compare_jump(false),
            C::CopyChangeAcross => self.compare_copy(true),
            C::TakeChangeAcross => self.compare_copy(false),
            C::CopyLineAcross => self.compare_copy_line(),
            C::GoToLine => {
                if self.docs.active_ready().is_some() {
                    self.ui.naming = false;
                    self.ui.focus_field(BarField::Goto);
                    self.ui.goto.select_all();
                    self.caret_reset();
                }
            }
            C::ZoomIn => self.set_zoom(metrics::zoom_stepped(self.docs.zoom, 1)),
            C::ZoomOut => self.set_zoom(metrics::zoom_stepped(self.docs.zoom, -1)),
            C::ZoomReset => self.set_zoom(100),
            C::ToggleWhitespace => self.docs.whitespace = !self.docs.whitespace,
            C::ToggleWrap => {
                self.docs.wrap = !self.docs.wrap;
                self.docs.sync_wrap();
            }
            C::ToggleMinimap => self.docs.minimap = !self.docs.minimap,
            C::ToggleFormatBar => self.docs.format_bar = !self.docs.format_bar,
            C::ToggleBookmark => {
                if let Some(r) = self.docs.active_ready_mut() {
                    r.toggle_bookmark();
                }
            }
            C::NextBookmark | C::PreviousBookmark => {
                if !self.docs.go_to_bookmark(id == C::NextBookmark) {
                    self.docs.set_toast(strings::NO_BOOKMARKS);
                }
                self.caret_reset();
            }
            C::CopyBookmarkedLines => {
                self.copy_bookmarked();
            }
            C::CutBookmarkedLines | C::DeleteBookmarkedLines => {
                if (id == C::DeleteBookmarkedLines || self.copy_bookmarked())
                    && self.edit(EditOp::DeleteBookmarked)
                {
                    // The lines the marks stood on are gone; Undo brings the marks back (`bookmark_undo`).
                    if let Some(r) = self.docs.active_ready_mut() {
                        r.bookmarks.clear();
                    }
                }
            }
            C::ClearBookmarks => {
                if let Some(r) = self.docs.active_ready_mut() {
                    r.bookmarks.clear();
                }
            }
            C::ToggleFold => {
                if let Some(r) = self.docs.active_ready_mut()
                    && !r.toggle_fold()
                {
                    self.docs.set_toast(strings::NO_BLOCK);
                }
                self.caret_reset();
            }
            C::FoldAll => {
                if let Some(r) = self.docs.active_ready_mut() {
                    match r.fold_all() {
                        (0, _) if r.view.folds.is_empty() => {
                            self.docs.set_toast(strings::NO_BLOCKS)
                        }
                        (_, true) => self.docs.set_toast(strings::FOLD_ALL_PART),
                        _ => {}
                    }
                }
                self.caret_reset();
            }
            C::UnfoldAll => {
                if let Some(r) = self.docs.active_ready_mut() {
                    r.unfold_all();
                }
            }
            C::ToggleSplit => {
                // The split is what a comparison stands on.
                self.compare_stop();
                if !self.docs.toggle_split() {
                    self.docs.set_toast(strings::SPLIT_NEEDS_TWO);
                }
            }
            C::ShowInOtherPane => {
                self.compare_stop();
                if self.docs.show_in_other_pane() {
                    self.ui.find_focused = false;
                } else {
                    self.docs.set_toast(strings::SPLIT_NEEDS_TWO);
                }
            }
            // Previews not offered (in mdview without it, the pane in the build that needs it)
            // do nothing from their keys.
            C::PreviewInViewer | C::PreviewSideBySide if !self.docs.viewer => {}
            C::PreviewPane | C::VisualEdit if !self.docs.pane => {}
            C::PreviewInViewer => self.preview(false),
            C::PreviewSideBySide => self.preview(true),
            C::PreviewPane => self.toggle_preview_pane(),
            C::VisualEdit => self.toggle_visual(),
            C::FocusOther => {
                if self.docs.focus_other() {
                    self.ui.find_focused = false;
                    self.caret_reset();
                } else {
                    self.docs.set_toast(strings::NO_OTHER_PANE);
                }
            }
            C::RecordMacro if self.macros.playing => {}
            C::RecordMacro => {
                if self.macros.recording.is_some() {
                    match self.macros.finish() {
                        0 => self.docs.set_toast(strings::MACRO_EMPTY),
                        n => self.docs.set_toast(&strings::macro_recorded(n)),
                    }
                } else {
                    self.macros.recording = Some(Vec::new());
                    self.docs.set_toast(strings::MACRO_RECORDING);
                }
                self.docs.recording = self.macros.recording.is_some();
            }
            C::SaveMacroAs => {
                if self.macros.recording.is_some() {
                    self.docs.set_toast(strings::MACRO_BUSY);
                } else if self.macros.last().is_empty() {
                    self.docs.set_toast(strings::NO_MACRO);
                } else {
                    // The Go to box asks for the name, in the find box's place.
                    self.ui.naming = true;
                    self.ui.focus_field(BarField::Goto);
                    self.ui.goto.clear();
                }
            }
            C::DeleteMacros => self.open_dialog(DialogKind::Macros),
            C::PlayMacro => self.play_macro(false),
            C::PlayMacroToEnd => self.play_macro(true),
            C::ShowShortcuts => self.open_dialog(DialogKind::Shortcuts),
            C::About => self.open_dialog(DialogKind::About),
            C::Settings => self.open_settings(),
            C::CompleteWord => self.open_completion(true),
            C::OpenSnippets => self.open_snippets_file(),
            C::AiFormat => self.ai_builtin(mdedit_core::ai::FORMAT, "Format as Markdown"),
            C::AiFix => self.ai_builtin(mdedit_core::ai::FIX, "Fix Markdown"),
            C::AiRewrite => self.ai_open_instruction(),
            C::AiEditPrompts => self.ai_edit_prompts(),
            C::AiSettings => self.ai_open_settings(),
            C::AiCancel => self.ai_cancel(),
            C::AiShowResult => self.ai_show_kept(),
            C::SplitIntoNotes => {
                self.plan_open_active();
            }
            C::AiRuns => self.open_runs(),
            // The keyboard's row of the Notes pane when it has notes under it (pictures plan
            // 4.2); otherwise the window opens empty, as it does from anywhere else.
            C::AiTaskFiles => match self
                .library_keyboard_row()
                .filter(|&i| self.library_row_has_notes(i))
            {
                Some(i) => self.task_from_library(i),
                // On the task the window last closed on (the hand-driven run, finding 10).
                None => self.task_open(
                    crate::task_ui::TaskKind::of_pref(self.docs.prefs.ai_task),
                    Vec::new(),
                ),
            },
            C::AiTaskThisFile => {
                let path = self
                    .docs
                    .active_doc()
                    .and_then(|d| d.path.clone())
                    .filter(|_| self.docs.active_doc().is_some());
                match path {
                    Some(p) => self.task_open_on_file(p),
                    None => self.docs.fail_toast(
                        "AI task on this file\u{2026} needs a file on disk: save it first.",
                    ),
                }
            }
            C::Language => self.open_languages(),
            C::Library => self.library_open(),
            C::LibraryAdd => self.library_add(),
            C::LibraryAddFolder => self.import_choose_folder(),
            C::LibraryEdit => self.library_edit(),
            C::ShowInLibrary => self.library_show_file(),
            C::NextTab => self.docs.step_tab(true),
            C::PreviousTab => self.docs.step_tab(false),
            C::Escape => self.escape(),
            C::MakeDefault => self.make_default(),
            C::CloseOtherTabs | C::PinTab | C::CopyFilePath | C::ShowInFileManager => {
                if let Some(i) = self.docs.active() {
                    self.tab_command(id, i);
                }
            }
        }
        self.caret_reset();
        self.redraw();
    }

    /// Makes mdedit the default application for text files and says how it went (off Windows).
    fn make_default(&mut self) {
        #[cfg(not(windows))]
        {
            use mdshared_ui::desktop_entry::{EDITOR_MIME_TYPES, make_default};
            match make_default("mdedit", EDITOR_MIME_TYPES) {
                Ok(()) => self
                    .docs
                    .set_toast("mdedit is now the default for text files"),
                Err(e) => self
                    .docs
                    .fail_toast(&format!("Could not set the default: {e}")),
            }
        }
    }

    /// Escape peels one layer: a menu, a dialog, the find box's focus, the find, the selection.
    /// Plays the macro once, or again and again for as long as each run leaves the caret on
    /// a later line than the one before (a macro that ends with Down goes through the file).
    /// A question or a menu that a key opens ends it.
    pub(super) fn play_macro(&mut self, to_end: bool) {
        if self.macros.playing {
            return;
        }
        if self.macros.recording.is_some() {
            self.docs.set_toast(strings::MACRO_BUSY);
            return;
        }
        if self.macros.last().is_empty() {
            self.docs.set_toast(strings::NO_MACRO);
            return;
        }
        let steps = self.macros.steps.clone();
        let mods = self.mods;
        self.macros.playing = true;
        let line = |app: &Self| {
            app.docs
                .active_ready()
                .map(|r| r.buffer.line_of(r.view.sel.caret))
        };
        let mut runs = 0;
        'runs: loop {
            let before = line(self);
            // A macro recorded before the Menu key and Shift+F10 were left out may hold one: it
            // is passed over, as it would have opened a menu and stopped the run (F5).
            for step in steps
                .iter()
                .filter(|s| !crate::keys::opens_menu(&s.key, s.mods))
            {
                self.mods = step.mods;
                self.key_pressed(step.key.clone(), step.typed.as_deref());
                if self.ui.dialog.is_some() || self.ui.popup.is_some() {
                    break 'runs;
                }
            }
            runs += 1;
            if !to_end || runs >= crate::macros::RUNS_MAX {
                break;
            }
            if line(self).zip(before).is_none_or(|(now, was)| now <= was) {
                break;
            }
            // The empty line after the file's last line break is not one more line to do.
            if self.docs.active_ready().is_some_and(|r| {
                let last = r.buffer.len_lines().saturating_sub(1);
                r.buffer.line_of(r.view.sel.caret) == last && r.buffer.line_range(last).is_empty()
            }) {
                break;
            }
        }
        self.mods = mods;
        self.macros.playing = false;
        if to_end {
            self.docs.set_toast(&strings::macro_ran(runs));
        }
        self.caret_reset();
    }

    pub(super) fn escape(&mut self) {
        if self.ui.popup.take().is_some() {
            return;
        }
        if self.ai_escape() {
            return;
        }
        if self.ui.dialog.is_some() {
            self.close_dialog();
            return;
        }
        if self.dismiss_undo_check() {
            return;
        }
        if self.ui.find_focused {
            self.ui.find_focused = false;
            if self.ui.field == BarField::Goto {
                self.ui.field = BarField::Find;
            }
            return;
        }
        if self.ui.replace_open {
            self.close_replace();
            return;
        }
        // Visual editing: Esc puts the open block back on the page.
        if self.visual_block().is_some() {
            self.close_block();
            return;
        }
        let has_query = self
            .docs
            .active_ready()
            .is_some_and(|r| !r.find.text.is_empty());
        if has_query {
            self.ui.find.clear();
            self.docs.find_clear();
            return;
        }
        if self.compare.is_some() {
            self.compare_stop();
            return;
        }
        if let Some(r) = self.docs.active_ready_mut() {
            r.view.sel = mdedit_core::Selection::at(r.view.sel.caret);
        }
    }

    // ---- wakes and timers --------------------------------------------------------------------

    pub(super) fn woken(&mut self, wake: Wake) {
        self.woken_here(wake);
        self.popup_keeps_its_doc();
    }

    fn woken_here(&mut self, wake: Wake) {
        match wake {
            Wake::Open(paths) => {
                for path in paths {
                    self.dropped(path);
                }
            }
            Wake::Menu(item) => {
                use mdshared_ui::menu_bar::AppCommand;
                self.command(match item {
                    AppCommand::About => C::About,
                    AppCommand::Settings => C::Settings,
                    AppCommand::Quit => C::Exit,
                });
            }
            Wake::Instance => {
                let requests: Vec<Request> = self
                    .incoming
                    .as_ref()
                    .map(|r| r.try_iter().collect())
                    .unwrap_or_default();
                self.handed_over(requests);
            }
            // The pane's answer is taken in by the pass after this event (`preview_sync`).
            Wake::Preview => self.ai_poll_panes(),
            Wake::Ai => self.ai_wake(),
            Wake::Link => {
                // The links are over; the next frame no longer shows the mark, and an open menu
                // that checks "Preview in mdview" no longer does.
                self.docs.links.take_gone();
                self.follow_links();
                // Or the viewer is one that cannot show a document without a file.
                if self.docs.links.take_older() {
                    self.docs.set_toast(strings::PREVIEW_VIEWER_OLDER);
                }
            }
            Wake::Files => {
                if let Some(w) = &self.watcher {
                    w.woken();
                }
                self.workflow_refresh_tabs();
            }
            Wake::Loaded | Wake::Found | Wake::Highlight => {
                self.drain();
            }
            Wake::Results => {
                self.ui.results.poll();
                self.replace_poll();
            }
            // Taken for a read that has finished; a pane hidden meanwhile drops it.
            Wake::Library => self.library_read_take(),
            // The import's walk is done: its plan opens, unless the folder was let go of.
            Wake::Import => self.import_take(),
            Wake::MoveNotes => self.move_take(),
            #[cfg(target_os = "macos")]
            Wake::ClipboardImage => self.take_clipboard_image(),
            Wake::LibraryDeleteChecked => self.library_take_delete(),
            Wake::SplitWritten => self.split_take_written(),
            Wake::UndoChecked => self.take_undo_check(),
            Wake::HistoryReady => self.history_take_results(),
            Wake::WorkflowRead => self.take_workflow_read(),
            Wake::WorkflowTabs => self.take_workflow_tabs(),
            Wake::WorkflowFiles => self.take_workflow_files(),
            Wake::SplitPrepared => self.take_split_preview(),
            // The task window's folder is read: the pass after this adds its files, or nothing
            // when it was stopped.
            Wake::Task => self.task_add_take(),
            Wake::Outline => {
                self.ui.outline.poll();
            }
            Wake::Motion => self.motion.refresh(),
            Wake::HighContrast(on) => self.high_contrast_came(on),
            Wake::Compare => {
                self.compare_timer(Instant::now());
            }
            Wake::Palette => {
                if self.palette.poll() {
                    self.palette
                        .sync(&self.docs, &self.ui, &mut self.macros, true);
                    self.palette.tick += 1;
                }
            }
            Wake::Update(updater::Answer::Repaired(result)) => {
                if let Err(e) = result {
                    eprintln!("mdedit: could not put the AI engine in place: {e}");
                    self.docs.fail_toast(&strings::repair_failed(&e));
                }
            }
            Wake::Update(updater::Answer::Update(updater::Event::Checked { manual, result })) => {
                self.session.update_checked = updater::unix_now();
                if let Some(text) = self.docs.updates.checked(&updater::APP, manual, result) {
                    self.docs.set_toast(&text);
                }
            }
            Wake::Update(updater::Answer::Update(updater::Event::Installed(result))) => {
                // `finished` answers only when the installation failed.
                if let Some(text) = self.docs.updates.finished(&updater::APP, result) {
                    self.docs.fail_toast(&text);
                }
            }
            Wake::Update(updater::Answer::Installed(result)) => {
                // The bar puts the offer back on a failure; a refusal the toolkit names says why
                // in the app's words, and anything else keeps the bar's own message.
                let refusal = result.as_ref().err().and_then(updater::refusal_text);
                let ordinary = self
                    .docs
                    .updates
                    .finished(&updater::APP, result.map_err(|e| e.to_string()));
                if let Some(text) = refusal.map(str::to_string).or(ordinary) {
                    self.docs.set_toast(&text);
                }
            }
            #[cfg(not(windows))]
            Wake::Dialog(picked) => self.dialog_done(picked),
            Wake::TaskFiles(task, paths) => {
                self.dialog_busy = false;
                if self.task.as_ref().is_some_and(|s| s.id == task) {
                    self.task_add_paths(paths);
                }
            }
        }
        self.redraw();
    }

    // ---- updates -----------------------------------------------------------------------------

    /// At launch: clears what an earlier update left behind, puts in place a program missing
    /// beside the executable when launch checks are enabled, and looks for a newer version
    /// when a check is due. The clearing, the repair
    /// and the look are on their own thread, and none of them runs for a launch without a
    /// session or for a copy that cannot update itself.
    ///
    /// One thing is done here, on the main thread, before the first frame, for every launch:
    /// the updater's session is opened ([`updater::start_session`]), which names the
    /// installation's files and takes the identity of the running executable. No lock is held
    /// and nothing is hashed or fetched. `--trace` prints its end as the stage "updater
    /// session", after "event loop" (release review 1.8.0, 7).
    pub(super) fn updates_at_launch(&mut self) {
        // The session is made here, once, whether or not this launch looks: the identity of the
        // executable it checks must be the one this process started from.
        updater::start_session();
        self.trace.stage("updater session");
        if self.session_path.is_none() || !self.save {
            return;
        }
        let Some(Ok(session)) = updater::session() else {
            return;
        };
        let due = updater::check_due(
            self.docs.check_updates,
            true,
            self.session.update_checked,
            updater::unix_now(),
        );
        let wake = self.docs.waker();
        updater::spawn_look(
            Some(session.clone()),
            true,
            self.docs.check_updates,
            due.then_some(false),
            move |a| wake(Wake::Update(a)),
        );
    }

    /// Looks for a newer version now, because the user asked: the answer always shows. A
    /// program missing beside the executable is put in place first, from this version's release.
    pub(super) fn check_for_updates(&mut self) {
        let wake = self.docs.waker();
        let session = updater::session().and_then(|s| s.as_ref().ok()).cloned();
        updater::spawn_look(session, false, true, Some(true), move |a| {
            wake(Wake::Update(a))
        });
    }

    /// Downloads and swaps in the version that was offered, on its own thread.
    pub(super) fn install_update(&mut self) {
        let session = match updater::session() {
            None => {
                self.docs.set_toast(updater::NOT_INSTALLED);
                return;
            }
            Some(Err(e)) => {
                let text = updater::refusal_text(e).map_or_else(|| e.to_string(), str::to_string);
                self.docs.set_toast(&text);
                return;
            }
            Some(Ok(session)) => session,
        };
        let Some(offer) = self.docs.updates.begin() else {
            return;
        };
        self.docs
            .updates
            .set_relaunch(mdshared_app::relaunch::target(Some(session.files())));
        let wake = self.docs.waker();
        updater::spawn_install(session, offer, updater::fetch, move |r| {
            wake(Wake::Update(updater::Answer::Installed(r)))
        });
    }

    pub(super) fn dropped(&mut self, path: PathBuf) {
        if self.parts_review_open() {
            return;
        }
        if self.task_is_open() {
            self.task_add_paths(vec![path]);
            return;
        }
        self.open(&path);
        self.redraw();
    }

    fn caret_blink_at(
        &mut self,
        now: Instant,
        interval: impl FnOnce() -> Option<Duration>,
    ) -> Option<Instant> {
        if self.ui.caret_due.is_none_or(|due| now >= due) {
            let on = match interval() {
                Some(period) => {
                    let on = self.ui.caret_due.is_none() || !self.ui.caret_on;
                    self.ui.caret_due = Some(now + period);
                    on
                }
                None => {
                    self.ui.caret_due = None;
                    true
                }
            };
            self.wants_frame |= self.ui.caret_on != on;
            self.ui.caret_on = on;
        }
        self.ui.caret_due
    }

    /// Runs whatever timers are due and returns the next deadline.
    pub(super) fn timers(&mut self, now: Instant) -> Option<Instant> {
        /// How often the AI strip moves.
        const AI_TICK: Duration = Duration::from_millis(50);
        let mut next: Option<Instant> = None;
        let mut at = |t: Instant| next = Some(next.map_or(t, |n| n.min(t)));
        if let Some(due) = self.history_exit_tick(now) {
            at(due);
        }
        // Caret blink, only while the window has focus and the text or the find box has the keys,
        // and no menu is open: a menu holds the caret still, shown (`compose_frame`).
        let blinking = self.focused
            && self.ui.popup.is_none()
            && if self.parts_review_open() {
                self.parts_rename_area().is_some()
            } else {
                self.ui.find_focused
                    || self.text_focused()
                    || self.palette_open()
                    || self.task_is_open()
            };
        if blinking {
            if let Some(due) = self.caret_blink_at(now, platform::caret_blink_time) {
                at(due);
            }
        } else {
            self.ui.caret_due = None;
        }
        // A running AI rewrite: the status bar's strip moves (only that strip is redrawn).
        if self.docs.ai_status.is_some() {
            let due = *self.ai_tick.get_or_insert(now + AI_TICK);
            if now >= due {
                self.docs.ai_phase = self.docs.ai_phase.wrapping_add(1);
                self.ai_tick = Some(now + AI_TICK);
                self.wants_frame = true;
            }
            at(self.ai_tick.unwrap_or(now + AI_TICK));
        } else {
            self.ai_tick = None;
        }
        // A review's tick not yet shown on the AFTER page.
        if let Some(due) = self.ai_review_due(now) {
            at(due);
        }
        // Something moves: the frame the animator asked for.
        if let Some(due) = self.motion.due {
            if now >= due {
                self.motion.due = None;
                self.wants_frame = true;
            } else {
                at(due);
            }
        }
        // The tooltip's wait for the pointer's rest; showing it is a frame of its own (it fades
        // in), so the animator asks for the next ones.
        if let Some(due) = self.ui.tip.deadline() {
            if now >= due {
                if self.ui.tip.tick(now) {
                    self.redraw();
                }
            } else {
                at(due);
            }
        }
        // The pointer resting on a menu item with a submenu; no menu, no timer.
        if let Some(due) = self.ui.popup.as_ref().and_then(Popup::deadline) {
            if now >= due {
                if self.with_popup_transition(|p| p.tick(now)) == Some(true) {
                    self.redraw();
                }
            } else {
                at(due);
            }
        }
        // A held scroll bar's track pages again; nothing is held, no deadline, no wake.
        if let Some(due) = self.ui.bars.deadline() {
            if now >= due {
                self.bar_tick(now);
            }
            if let Some(d) = self.ui.bars.deadline() {
                at(d);
            }
        }
        // The same for the cards' bars: the AI review, the task window's list.
        if self.ai_panel_open()
            && let Some(due) = self.ai_bar_tick(now)
        {
            at(due);
        }
        if self.task_is_open()
            && let Some(due) = self.task_bar_tick(now)
        {
            at(due);
        }
        if self.notes_plan_open()
            && let Some(due) = self.notes_plan_bar_tick(now)
        {
            at(due);
        }
        if self.parts_review_open()
            && let Some(due) = self.parts_bar_tick(now)
        {
            at(due);
        }
        if let Some(until) = self.toast_until {
            if now >= until {
                self.toast_until = None;
                self.wants_frame = true;
            } else {
                at(until);
            }
        }
        if self.motion.toast_unseen(self.docs.toast_line(), now) {
            // A message set since the last frame.
            self.wants_frame = true;
        }
        if let Some(due) = self.ui.autoscroll_due {
            if now >= due {
                if matches!(self.ui.drag, Some(Drag::LibraryNote { moving: true, .. })) {
                    // A note held at the pane's edge: the list moves under it.
                    self.library_drag_scroll();
                } else {
                    self.autoscroll();
                    self.ui.autoscroll_due = matches!(
                        self.ui.drag,
                        Some(Drag::Select { .. } | Drag::Column { .. })
                    )
                    .then(|| now + AUTOSCROLL_TICK);
                }
            }
            if let Some(d) = self.ui.autoscroll_due {
                at(d);
            }
        }
        // The palette's query box and the plan screen's rename: a drag held past an end, or
        // the edit menu's submenu delay.
        if let Some(due) = self.palette_text_deadline() {
            if now >= due {
                self.palette_text_tick(now);
            }
            if let Some(d) = self.palette_text_deadline() {
                at(d);
            }
        }
        if let Some(due) = self.plan_text_deadline() {
            if now >= due {
                self.plan_text_tick(now);
            }
            if let Some(d) = self.plan_text_deadline() {
                at(d);
            }
        }
        if let Some(due) = self.parts_rename_deadline() {
            if now >= due {
                self.parts_rename_tick(now);
            }
            if let Some(d) = self.parts_rename_deadline() {
                at(d);
            }
        }
        if let Some(due) = self.task_field_deadline() {
            if now >= due {
                self.task_field_tick(now);
            }
            if let Some(d) = self.task_field_deadline() {
                at(d);
            }
        }
        if let Some(due) = self.task_rewrite_retry(now) {
            at(due);
        }
        if let Some(due) = self.task_rewrite_closes(now) {
            at(due);
        }
        // The selection of the bar's box held past one of its ends: its text scrolls on.
        if let Some(due) = self.field_pointer.deadline() {
            if now >= due {
                self.field_tick(now);
            }
            if let Some(d) = self.field_pointer.deadline() {
                at(d);
            }
        }
        if self.compare.is_some()
            && let Some(due) = self.compare_timer(now)
        {
            at(due);
        }
        if let Some(due) = self.ai.url_due {
            if now >= due {
                self.ai.url_due = None;
                self.ai_settings_needs();
                self.ai_settings_refresh();
            } else {
                at(due);
            }
        }
        if let Some(due) = self.preview.as_ref().and_then(|p| p.picture_deadline()) {
            if now >= due {
                self.preview_picture(now);
            } else {
                at(due);
            }
        }
        if let Some(due) = self.find_due {
            if now >= due {
                self.find_due = None;
                self.docs.refind();
                self.wants_frame = true;
            } else {
                at(due);
            }
        }
        if let Some(due) = self.size_save_due {
            if now < due {
                at(due);
            } else if self.history_worker.saves == 0 && !self.history_exit_bypass {
                self.size_save_due = None;
                self.save_size();
                self.save_session();
            }
        }
        if let Some(due) = self.link_due {
            at(due);
        }
        if let Some(due) = self.run_due {
            if now >= due {
                self.run_due = None;
                if let Some(id) = self.args.run {
                    self.command(id);
                }
            } else {
                at(due);
            }
        }
        if let Some(due) = self.exit_due {
            if now >= due {
                self.exit_due = None;
                self.timed_exit();
            } else {
                at(due);
            }
        }
        next
    }

    pub(super) fn save_size(&mut self) {
        let Some(w) = &self.window else { return };
        if w.is_minimized() == Some(true) {
            return;
        }
        // The CONTENT size (the window reports the surface, margin included, with the client-drawn
        // shadow), so the saved size does not grow by the margin on every start.
        let surface = w.inner_size();
        let content = self.content_size(surface.width, surface.height);
        let (lw, lh) = logical_size(content, w.scale_factor());
        self.session.set_window_size(lw, lh, w.is_maximized());
        if self.save
            && self.session_path.is_some()
            && w.fullscreen().is_none()
            && self.tiling.before(w).is_none()
            && let Some(state) = mdshared_ui::window_state::capture(w)
        {
            self.session.window_state = Some(state.to_setting());
        }
    }

    /// The exit while the windows are side by side: the place the window had before is the one
    /// the next start gets, and the viewer is told to go back to its own. True when that was
    /// so: the size is saved then, and [`save_size`](Self::save_size) would save the half.
    pub(super) fn leave_side_by_side(&mut self) -> bool {
        let Some(w) = self.window.clone() else {
            return false;
        };
        let Some(before) = self.tiling.before(&w) else {
            return false;
        };
        self.tiling.forget();
        let content = self.content_size(before.inner.0, before.inner.1);
        let (lw, lh) = logical_size(content, w.scale_factor());
        self.session.set_window_size(lw, lh, before.maximized);
        if !before.maximized {
            (self.session).set_window_position(before.outer.x, before.outer.y);
        }
        mdshared_app::sister::send(crate::link::VIEWER, &super::handoff::unplace_request());
        true
    }

    /// `--type-steps`: one keystroke per frame at the caret, then a summary of the time from
    /// keystroke to pixels (the edit plus the frame's own work) and exit without saving.
    pub(super) fn type_step(&mut self) {
        let Some(n) = self.type_steps else { return };
        if n == 0 {
            let (p50, p95, max) = summary(&self.type_times);
            let count = self.type_times.len().max(1) as f64;
            eprintln!(
                "mdedit: {} keystrokes at {}x{} px, keystroke to pixels: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; mean edit {:.3} ms",
                self.type_times.len(),
                self.size.0,
                self.size.1,
                p50,
                p95,
                max,
                self.type_edit_ms / count,
            );
            if let Some(line) = self.preview_summary() {
                eprintln!("mdedit: {line}");
            }
            self.timed_exit();
            return;
        }
        self.type_steps = Some(n - 1);
        let k = self.type_count;
        self.type_count += 1;
        let letter = &TYPE_TEXT[k % TYPE_TEXT.len()..][..1];
        let op = match k {
            _ if k % 61 == 60 => EditOp::Newline,
            _ if k % 23 == 22 => EditOp::Backspace,
            _ => EditOp::Insert(letter),
        };
        let frames = self.step_times.len();
        let t = Instant::now();
        self.docs.edit(op, self.service.as_ref());
        let edit = crate::trace::ms(t.elapsed());
        self.draw();
        if self.step_times.len() > frames {
            let own = self.step_times.last().map_or(0.0, FrameTimes::own_ms);
            self.type_times.push(edit + own);
            self.type_edit_ms += edit;
        }
    }

    /// `--scroll-steps`: one wheel step per frame, down and back at the ends, then a summary and
    /// exit.
    pub(super) fn step(&mut self) {
        let Some(n) = self.steps else { return };
        if n == 0 {
            let own: Vec<f64> = self.step_times.iter().map(FrameTimes::own_ms).collect();
            let (p50, p95, max) = summary(&own);
            let mean = |f: fn(&FrameTimes) -> Duration| {
                self.step_times
                    .iter()
                    .map(|t| crate::trace::ms(f(t)))
                    .sum::<f64>()
                    / self.step_times.len().max(1) as f64
            };
            eprintln!(
                "mdedit: {} scroll steps at {}x{} px, own work: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms; mean layout {:.2} paint {:.2} compose {:.2} copy {:.2}, OS present {:.2}",
                own.len(),
                self.size.0,
                self.size.1,
                p50,
                p95,
                max,
                mean(|t| t.layout),
                mean(|t| t.paint),
                mean(|t| t.compose),
                mean(|t| t.copy),
                mean(|t| t.present),
            );
            self.timed_exit();
            return;
        }
        self.steps = Some(n - 1);
        if let Some(r) = self.docs.active_ready_mut() {
            let d = if self.step_down { 1.0 } else { -1.0 };
            if r.wrapped() {
                // Turn where a step moves nothing: an end of the document.
                let before = (r.view.top, r.view.top_row);
                view::scroll_rows(r, d * metrics::WHEEL_LINES);
                if (r.view.top, r.view.top_row) == before {
                    self.step_down = !self.step_down;
                }
            } else {
                let max = metrics::max_top(r.buffer.len_lines(), r.view.view_lines);
                if self.step_down && r.view.top >= max {
                    self.step_down = false;
                } else if !self.step_down && r.view.top <= 0.0 {
                    self.step_down = true;
                }
                let d = if self.step_down { 1.0 } else { -1.0 };
                r.view.top = metrics::clamp_top(
                    r.view.top + d * metrics::WHEEL_LINES,
                    r.buffer.len_lines(),
                    r.view.view_lines,
                );
            }
        }
        self.draw();
    }
}

#[test]
fn disabling_blink_at_its_deadline_keeps_the_caret_visible() {
    let mut a = super::files_tests::app();
    let now = Instant::now();
    for was_visible in [true, false] {
        a.ui.caret_due = Some(now);
        a.ui.caret_on = was_visible;
        a.wants_frame = false;
        assert_eq!(a.caret_blink_at(now, || None), None);
        assert!(a.ui.caret_on);
        assert_eq!(a.wants_frame, !was_visible);
    }
}
