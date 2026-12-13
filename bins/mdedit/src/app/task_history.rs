//! The AI task window's prompt history (D-312): the ▾ at the right end of the instruction box
//! opens the task's last instructions run, newest first. A line fills the box; nothing runs until
//! the usual button. The file is `prompt-history.txt` beside `ai-prompts.md`, read only when the
//! list opens and before each change, so nothing is added to the launch path, and written
//! whole with `write_atomic`. An instruction goes in when a run sends it, never while typing.

use super::*;
use crate::keys::KeyName;
use crate::task_ui::{Focus, Hit, TaskKind};
use mdedit_core::prompt_history::{self as history, History};

pub(super) fn history_unreadable(why: impl std::fmt::Display) -> String {
    format!(
        "The instruction history ({}) could not be read, so it is left as it is: {why}",
        history::FILE
    )
}

fn parse_history(bytes: &[u8]) -> Result<History, String> {
    if bytes.contains(&0) {
        return Err(history_unreadable(
            "the file contains NUL bytes and may be UTF-16",
        ));
    }
    std::str::from_utf8(bytes)
        .map(|text| History::parse(text.strip_prefix('\u{feff}').unwrap_or(text)))
        .map_err(|_| history_unreadable("the file is not UTF-8"))
}

impl App {
    /// The history file, beside the settings file; none for a build with no settings folder.
    pub(super) fn prompt_history_path(&self) -> Option<PathBuf> {
        self.snippets_path()
            .map(|p| p.with_file_name(history::FILE))
    }

    /// Whether the window keeps a history: the setting is on and there is a folder for it.
    pub(super) fn task_history_kept(&self) -> bool {
        self.docs.prefs.ai_history && self.prompt_history_path().is_some()
    }

    /// The file as it is now: empty when there is none. One that is there and cannot be read,
    /// or is larger than a history is ever written, is the error, in words for the window: it
    /// is not taken for an empty history, which the next change would then write over it
    /// (release review 1.8.0, 13). Never read past the limit.
    fn prompt_history_bytes(&self) -> Result<Vec<u8>, String> {
        let Some(path) = self.prompt_history_path() else {
            return Ok(Vec::new());
        };
        match crate::library_pane::read_regular_bounded(&path, history::MAX_BYTES as usize) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(history_unreadable(e)),
        }
    }

    fn prompt_history_read(&self) -> Result<History, String> {
        parse_history(&self.prompt_history_bytes()?)
    }

    fn prompt_history_display(&self) -> (History, Option<String>) {
        let bytes = match self.prompt_history_bytes() {
            Ok(bytes) => bytes,
            Err(why) => return (History::default(), Some(why)),
        };
        match parse_history(&bytes) {
            Ok(history) => (history, None),
            Err(why) => {
                let mut readable = String::new();
                for line in bytes.split_inclusive(|&b| b == b'\n') {
                    if !line.contains(&0)
                        && let Ok(text) = std::str::from_utf8(line)
                    {
                        readable.push_str(text);
                    }
                }
                (
                    History::parse(readable.trim_start_matches('\u{feff}')),
                    Some(why),
                )
            }
        }
    }

    /// Writes the history whole; says so in the window when it cannot.
    fn prompt_history_write(&mut self, h: &History) -> bool {
        let Some(path) = self.prompt_history_path() else {
            return false;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match mdshared_app::settings::write_atomic(&path, &h.to_text()) {
            Ok(()) => true,
            Err(e) => {
                self.task_say(&format!("The instruction history was not saved: {e}"));
                false
            }
        }
    }

    /// The window's part after a run: an instruction that went out with a request goes to the
    /// top of its task's list. Not while typing, not for a run that sent nothing.
    pub(super) fn task_history_record(&mut self, kind: TaskKind, text: &str) {
        if text.trim().is_empty() || !self.task_history_kept() {
            return;
        }
        if matches!(kind, TaskKind::Parts | TaskKind::Split)
            && !self.split_runs_inline()
            && self.args.shot.is_none()
            && !self.disk_busy()
            && let Some(path) = self.prompt_history_path()
        {
            let text = text.to_owned();
            let now = unix_now();
            self.start_split_work(move || {
                super::plan_write::SplitWork::HistorySaved(record_history(&path, kind, &text, now))
            });
            return;
        }
        // A history that cannot be read is not added to: the file stays as it is.
        let Ok(mut h) = self.prompt_history_read() else {
            return;
        };
        let now = unix_now();
        if h.record(kind.prompt_kind(), text, now) {
            self.prompt_history_write(&h);
        }
    }

    /// The window's button and Settings: whether the box has its ▾, and the list closed when
    /// it has none.
    pub(super) fn task_history_sync(&mut self) {
        let kept = self.task_history_kept();
        if let Some(s) = self.task.as_mut() {
            if s.history_on != kept {
                s.history_on = kept;
                s.tick += 1;
            }
            if !kept {
                s.close_history();
            }
        }
    }

    /// Opens the list under the box, read from the file now.
    pub(super) fn task_history_open(&mut self) {
        self.task_history_sync();
        if !self
            .task
            .as_ref()
            .is_some_and(|s| s.history_on && !s.busy())
        {
            return;
        }
        let (h, unread) = self.prompt_history_display();
        let now = unix_now();
        let offset = crate::platform::utc_offset_minutes(now);
        if let Some(s) = self.task.as_mut() {
            s.history = h.list(s.task.prompt_kind()).to_vec();
            s.history_open = true;
            s.history_sel = None;
            s.history_top = 0;
            s.history_rows = 0;
            s.history_wheel = 0.0;
            s.history_now = (now, offset);
            s.dest_open = false;
            s.add_open = false;
            s.options_open = false;
            s.hover = None;
            s.focus = Focus::Instruction;
            s.cancel_fields();
            if unread.is_some() {
                s.notice = unread;
            }
            s.tick += 1;
        }
        self.hide_tip();
        self.redraw();
    }

    pub(super) fn task_history_close(&mut self) {
        if self.task.as_mut().is_some_and(|s| s.close_history()) {
            self.redraw();
        }
    }

    /// A line chosen: its words go in the box, the caret at their end, and the list closes.
    /// Nothing runs.
    pub(super) fn task_history_pick(&mut self, k: usize) {
        let Some(s) = self.task.as_mut() else { return };
        let Some(text) = s.history.get(k).map(|e| e.text.clone()) else {
            return;
        };
        s.instruction.set_text(&text);
        s.prompt_sel = None;
        s.blocked = None;
        s.focus = Focus::Instruction;
        s.close_history();
        s.tick += 1;
        self.caret_reset();
        self.redraw();
    }

    /// Delete: the highlighted line goes from the list and the file.
    pub(super) fn task_history_delete(&mut self, k: usize) {
        let Some(kind) = self.task.as_ref().map(|s| s.task.prompt_kind()) else {
            return;
        };
        let Some(text) = self
            .task
            .as_ref()
            .and_then(|s| s.history.get(k))
            .map(|e| e.text.clone())
        else {
            return;
        };
        let mut h = match self.prompt_history_read() {
            Ok(h) => h,
            Err(why) => {
                self.task_say(&why);
                return;
            }
        };
        if let Some(i) = h.list(kind).iter().position(|e| e.text == text) {
            h.remove(kind, i);
            self.prompt_history_write(&h);
        }
        if let Some(s) = self.task.as_mut() {
            if k < s.history.len() {
                s.history.remove(k);
            }
            s.history_sel = match s.history.len() {
                0 => None,
                n => Some(k.min(n - 1)),
            };
            s.tick += 1;
        }
        self.redraw();
    }

    /// "Clear this list": the task's list is emptied; the other tasks' lists stay.
    pub(super) fn task_history_clear(&mut self) {
        let Some(kind) = self.task.as_ref().map(|s| s.task.prompt_kind()) else {
            return;
        };
        let mut h = match self.prompt_history_read() {
            Ok(h) => h,
            Err(why) => {
                self.task_say(&why);
                return;
            }
        };
        h.clear(kind);
        self.prompt_history_write(&h);
        if let Some(s) = self.task.as_mut() {
            s.history.clear();
            s.history_sel = None;
            s.tick += 1;
        }
        self.redraw();
    }

    /// "Save this one…": the line the keys are on (the newest when none is) becomes a saved
    /// prompt of the task's kind, at the end of ai-prompts.md, as Save prompt adds one; the
    /// window says under which name. The pointer on its way to the link lights lines up but
    /// never chooses one, so the mouse saves what the keys chose, or the newest.
    pub(super) fn task_history_save(&mut self) {
        let Some((text, task)) = self.task.as_ref().and_then(|s| {
            let k = s.history_sel.unwrap_or(0);
            s.history.get(k).map(|e| (e.text.clone(), s.task))
        }) else {
            return;
        };
        let said = match self.ai_save_prompt_of(&text, task.prompt_kind()) {
            Ok(name) => {
                format!("Saved as \u{201c}{name}\u{201d}. Edit saved prompts to rename it.")
            }
            Err(why) => why,
        };
        let prompts = self.task_prompts(task);
        if let Some(s) = self.task.as_mut() {
            s.prompts = prompts;
            s.prompt_sel = None;
            s.close_history();
        }
        self.task_say(&said);
    }

    /// The keys while the list is open: Up and Down move, Enter fills the box, Esc and Alt+Up
    /// close, Delete takes the line out. Tab and any other key close it and go on to the
    /// window (false).
    pub(super) fn task_history_key(&mut self, name: &KeyName, mods: crate::keys::Mods) -> bool {
        let Some((n, sel)) = self.task.as_ref().map(|s| (s.history.len(), s.history_sel)) else {
            return false;
        };
        match name {
            KeyName::Down | KeyName::Up if mods.alt => {
                self.task_history_close();
                true
            }
            KeyName::Down | KeyName::Up => {
                if n > 0
                    && let Some(s) = self.task.as_mut()
                {
                    let down = *name == KeyName::Down;
                    let k = match sel {
                        None if down => 0,
                        None => n - 1,
                        Some(k) if down => (k + 1).min(n - 1),
                        Some(k) => k.saturating_sub(1),
                    };
                    s.history_sel = Some(k);
                    // In a window too short for every line, the list follows the keys.
                    s.history_top = crate::task_ui::history_keep(s.history_top, k, s.history_rows);
                    s.tick += 1;
                    self.redraw();
                }
                true
            }
            KeyName::Enter => {
                match sel {
                    Some(k) => self.task_history_pick(k),
                    None => self.task_history_close(),
                }
                true
            }
            KeyName::Escape => {
                self.task_history_close();
                true
            }
            KeyName::Delete => {
                if let Some(k) = sel {
                    self.task_history_delete(k);
                }
                true
            }
            _ => {
                self.task_history_close();
                false
            }
        }
    }

    /// The wheel while the list is open: it moves through the lines a short window has no
    /// room for, a line for each line's height of movement.
    pub(super) fn task_history_wheel(&mut self, dy: f32) {
        let Some(s) = self.task.as_mut() else { return };
        let n = s.history.len();
        if s.history_rows >= n || !dy.is_finite() {
            s.history_wheel = 0.0;
            return;
        }
        s.history_wheel += dy;
        let lines = (s.history_wheel / crate::task_ui::HISTORY_ROW_H).trunc();
        if lines == 0.0 {
            return;
        }
        s.history_wheel -= lines * crate::task_ui::HISTORY_ROW_H;
        let last = n - s.history_rows;
        let top = if lines > 0.0 {
            s.history_top.saturating_add(lines as usize).min(last)
        } else {
            s.history_top.saturating_sub((-lines) as usize)
        };
        if top != s.history_top {
            s.history_top = top;
            // The lit line was the one under the pointer before the lines moved: it is lit
            // again by the pointer's next move, never left on a line that slid away.
            if matches!(s.hover, Some(Hit::HistoryRow(_))) {
                s.hover = None;
            }
            s.tick += 1;
            self.redraw();
        }
    }

    /// A press while the list is open: on the list it is the list's; anywhere else it closes
    /// the list and goes no further, as a menu's does. True when the press was taken.
    pub(super) fn task_history_press(&mut self, hit: Option<Hit>) -> bool {
        if !self.task.as_ref().is_some_and(|s| s.history_open) {
            return false;
        }
        if hit.is_some_and(Hit::is_history) {
            return false;
        }
        if let Some(s) = self.task.as_mut() {
            s.pressed = None;
        }
        self.task_history_close();
        true
    }
}

/// Seconds since 1970, or 0 before it.
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn record_history(path: &Path, kind: TaskKind, text: &str, now: i64) -> Result<(), String> {
    let bytes = match crate::library_pane::read_regular_bounded(path, history::MAX_BYTES as usize) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Ok(()),
    };
    let Ok(mut entries) = parse_history(&bytes) else {
        return Ok(());
    };
    if entries.record(kind.prompt_kind(), text, now) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        mdshared_app::settings::write_atomic(path, &entries.to_text())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
