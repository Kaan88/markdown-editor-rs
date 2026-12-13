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

    pub(super) fn history_work<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        if self.split_runs_inline() || self.args.shot.is_some() {
            apply(self, run());
            return;
        }
        if let Err(error) = self.history_worker.submit(
            {
                let wake = self.docs.waker();
                move |event| wake(event)
            },
            run,
            apply,
        ) {
            self.task_say(&format!(
                "Could not start the instruction history worker: {error}"
            ));
        }
    }

    pub(super) fn history_save_work<T: Send + 'static>(
        &mut self,
        run: impl FnOnce() -> Result<T, String> + Send + 'static,
        apply: impl FnOnce(&mut Self, Result<T, String>) + Send + 'static,
    ) {
        if self.split_runs_inline() || self.args.shot.is_some() {
            apply(self, run());
            return;
        }
        let wake = self.docs.waker();
        match self.history_worker.submit(
            move |event| wake(event),
            run,
            move |app, result| {
                app.history_worker.saves -= 1;
                if let Err(why) = &result {
                    app.history_save_error = Some(why.clone());
                }
                apply(app, result);
            },
        ) {
            Ok(()) => {
                if self.history_worker.saves == 0 {
                    self.history_save_error = None;
                }
                self.history_worker.saves += 1;
            }
            Err(e) => self.task_say(&format!("Could not start the saved instruction write: {e}")),
        }
    }

    pub(super) fn history_take_results(&mut self) {
        while let Some(apply) = self.history_worker.take() {
            apply(self);
        }
        if self.history_worker.saves == 0 && self.history_exit_waiting {
            self.history_exit_waiting = false;
            self.history_exit_due = None;
            if let Some(why) = self.history_save_error.take() {
                if self.disk_timed_exit {
                    eprintln!("mdedit: the saved instruction write failed: {why}");
                } else {
                    self.disk_exit = None;
                    self.docs
                        .fail_toast(&format!("The saved instruction write failed: {why}. Retry the change, or close again to exit."));
                    self.redraw();
                }
            }
            self.resume_disk_exit();
        }
    }

    /// Only instructions that reached a request enter history.
    pub(super) fn task_history_record(&mut self, kind: TaskKind, text: &str) {
        if text.trim().is_empty() || !self.task_history_kept() {
            return;
        }
        let Some(path) = self.prompt_history_path() else {
            return;
        };
        let text = text.to_owned();
        let now = unix_now();
        self.history_save_work(
            move || record_history(&path, kind, &text, now),
            |app, result| {
                if let Err(why) = result {
                    app.task_say(&format!("The instruction history was not saved: {why}"));
                }
            },
        );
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
        let Some(path) = self.prompt_history_path() else {
            return;
        };
        let Some(s) = self.task.as_mut() else { return };
        let (id, kind) = (s.id, s.task);
        s.history.clear();
        s.history_open = true;
        self.history_generation = self.history_generation.wrapping_add(1);
        let generation = self.history_generation;
        let now = unix_now();
        self.history_work(
            move || {
                let (h, unread) = history_display(&path);
                (h, unread, crate::platform::utc_offset_minutes(now))
            },
            move |app, (h, unread, offset)| {
                if app.history_generation != generation {
                    return;
                }
                if let Some(s) = app
                    .task
                    .as_mut()
                    .filter(|s| s.id == id && s.task == kind && s.history_open)
                {
                    s.history = h.list(kind.prompt_kind()).to_vec();
                    s.history_sel = None;
                    s.history_now = (now, offset);
                    if unread.is_some() {
                        s.notice = unread;
                    }
                    s.tick += 1;
                }
                app.redraw();
            },
        );
        if let Some(s) = self.task.as_mut() {
            s.history_sel = None;
            s.history_top = 0;
            s.history_rows = 0;
            s.history_wheel = 0.0;
            s.dest_open = false;
            s.add_open = false;
            s.options_open = false;
            s.hover = None;
            s.focus = Focus::Instruction;
            s.cancel_fields();
            s.tick += 1;
        }
        self.hide_tip();
        self.redraw();
    }

    pub(super) fn task_history_close(&mut self) {
        self.history_generation = self.history_generation.wrapping_add(1);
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
        let Some(text) = self
            .task
            .as_ref()
            .and_then(|s| s.history.get(k))
            .map(|entry| entry.text.clone())
        else {
            return;
        };
        self.history_change(Some((k, text)));
    }

    /// "Clear this list": the task's list is emptied; the other tasks' lists stay.
    pub(super) fn task_history_clear(&mut self) {
        self.history_change(None);
    }

    fn history_change(&mut self, remove: Option<(usize, String)>) {
        let Some(path) = self.prompt_history_path() else {
            return;
        };
        let Some((id, task)) = self.task.as_ref().map(|s| (s.id, s.task)) else {
            return;
        };
        let generation = self.history_generation;
        self.history_save_work(
            move || {
                use super::disk_scan::{lock_settings_file, replace_checked_text, text_revision};
                let max = history::MAX_BYTES as usize;
                let _lock = lock_settings_file(&path).map_err(history_unreadable)?;
                let revision = text_revision(&path, max).map_err(history_unreadable)?;
                let mut h = parse_history(revision.as_ref().map_or(&[], |r| &r.bytes))?;
                let kind = task.prompt_kind();
                let pick = match remove {
                    Some((k, text)) => {
                        if let Some(i) = h.list(kind).iter().position(|entry| entry.text == text) {
                            h.remove(kind, i);
                        }
                        Some(k)
                    }
                    None => {
                        h.clear(kind);
                        None
                    }
                };
                replace_checked_text(&path, &revision, max, &h.to_text())
                    .map_err(history_unreadable)?;
                Ok::<_, String>((h.list(kind).to_vec(), pick))
            },
            move |app, result| {
                if let Err(why) = result {
                    app.task_say(&why);
                } else if let Ok((entries, pick)) = result
                    && app.history_generation == generation
                    && let Some(s) = app.task.as_mut().filter(|s| s.id == id && s.task == task)
                {
                    s.history = entries;
                    s.history_sel = pick
                        .filter(|_| !s.history.is_empty())
                        .map(|i| i.min(s.history.len() - 1));
                    s.tick += 1;
                    app.redraw();
                }
            },
        );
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
        let Some(path) = self.ai_prompts_path() else {
            self.task_say("There is no folder for the saved prompts file.");
            return;
        };
        if let Err(why) = self.ai_prompt_can_save(&path) {
            self.task_say(&why);
            return;
        }
        let id = self.task.as_ref().map(|s| s.id);
        self.task_history_close();
        let origin = super::disk_scan::WindowOrigin::of(self, super::disk_scan::ReadLane::History);
        let ticket = self.issue_prompt_read();
        self.history_save_work(
            move || {
                let name =
                    super::ai_events::save_workflow_prompt(&path, &text, task.prompt_kind())?;
                Ok::<_, String>((name, super::ai_events::read_workflow_prompts(Some(path))))
            },
            move |app, result| {
                let present = origin.current(app, super::disk_scan::ReadLane::History);
                let said = match result {
                    Ok((name, prompts)) => {
                        app.prompt_save_snapshot(ticket, prompts);
                        let prompts = app.task_prompts(task);
                        if let Some(s) = app
                            .task
                            .as_mut()
                            .filter(|s| present && Some(s.id) == id && s.task == task)
                        {
                            s.prompts = prompts;
                            s.prompt_sel = None;
                        }
                        format!("Saved as “{name}”. Edit saved prompts to rename it.")
                    }
                    Err(why) => {
                        app.prompt_save_completed(None);
                        why
                    }
                };
                if present {
                    app.task_say(&said);
                } else {
                    app.docs.set_toast(&said);
                    app.redraw();
                }
            },
        );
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

fn history_bytes(path: &Path) -> Result<Vec<u8>, String> {
    match crate::library_pane::read_regular_bounded(path, history::MAX_BYTES as usize) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(history_unreadable(e)),
    }
}

fn history_display(path: &Path) -> (History, Option<String>) {
    let bytes = match history_bytes(path) {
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

pub(super) fn record_history(
    path: &Path,
    kind: TaskKind,
    text: &str,
    now: i64,
) -> Result<(), String> {
    use super::disk_scan::{lock_settings_file, replace_checked_text, text_revision};
    let max = history::MAX_BYTES as usize;
    let _lock = lock_settings_file(path).map_err(history_unreadable)?;
    let revision = text_revision(path, max).map_err(history_unreadable)?;
    if let Ok(mut entries) = parse_history(revision.as_ref().map_or(&[], |r| &r.bytes))
        && entries.record(kind.prompt_kind(), text, now)
    {
        replace_checked_text(path, &revision, max, &entries.to_text())
            .map_err(history_unreadable)?;
    }
    Ok(())
}
