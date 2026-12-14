//! The hand-off with mdview: what the viewer asks of this window ("Edit in mdedit" opens a file at
//! a line), and what this window asks of the viewer ("Preview in mdview"). The protocol is in the
//! shared repository's `docs/SISTER.md`; `crate::link` keeps the viewer scrolled while a preview
//! lasts.

use super::*;
use crate::link;
use crate::ui::Popup;
use mdshared_app::sister::{self, Rect};
use mdshared_ui::place;

/// The right half of `area` for the viewer, once `set` has put this window on the left half;
/// `None` when the area is not known or `set` could not do it.
fn tiled(area: Option<Rect>, set: impl FnOnce(Rect) -> bool) -> Option<Rect> {
    let (left, right) = place::halves(area?);
    set(left).then_some(right)
}

/// Start the same viewer that the app's discovery offers in the Preview menu.
#[cfg(target_os = "linux")]
fn open_viewer(request: &Request) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    let exe = crate::preview_pane::viewer().ok_or_else(|| "mdview is not installed".to_string())?;
    let mut child = Command::new(exe)
        .args(request.args(link::VIEWER))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("mdview did not start: {e}"))?;
    std::thread::spawn(move || _ = child.wait());
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn open_viewer(request: &Request) -> Result<(), String> {
    sister::open(link::VIEWER, request)
}

impl App {
    /// What other launches and the viewer asked for since the last wake. A file is opened, shown
    /// at its line and column, and the window is raised, as a second launch always did. A live
    /// update (`follow`) only moves the caret in the file that is the active tab, and raises
    /// nothing. The caret goes where `--goto` puts it: in a same-file split, the pane with the
    /// keyboard.
    pub(super) fn handed_over(&mut self, requests: Vec<Request>) {
        for request in &requests {
            if request.closed {
                // The viewer closed its tab of this file or document: that preview is over.
                // (When the viewer is gone altogether it says nothing: see `Links::check`.)
                let path = Some(&request.path)
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| canonical_or_absolute(p))
                    .unwrap_or_default();
                (self.docs.links).closed(&path, request.doc.as_deref());
                self.follow_links();
                continue;
            }
            if request.unplace {
                // The viewer gave up the side-by-side arrangement (its tab or its window was
                // closed): this window goes back too. The viewer is not told; it knows.
                if let Some(w) = self.window.clone() {
                    self.tiling.restore(&w);
                }
                self.docs.links.side_by_side = false;
                continue;
            }
            let (line, col) = (
                request.line.map(|l| l as usize),
                request.column.map_or(1, |c| c as usize),
            );
            if request.path.as_os_str().is_empty() {
                // A document that has no file: the viewer asks for the one it previews.
                self.handed_untitled(request);
            } else if !request.follow {
                self.open(&request.path);
                self.ui.find_focused = false;
                if let Some(line) = line {
                    self.docs.go_to_or_wait(line, col);
                }
            } else if let Some(line) = line
                && self.docs.active_doc().is_some_and(|d| {
                    d.path.as_deref() == Some(canonical_or_absolute(&request.path).as_path())
                })
            {
                self.docs.go_to(line, col);
            }
        }
        if let Some(rect) = requests.iter().rev().find_map(|r| r.place) {
            self.place(rect);
        }
        let only_following = !requests.is_empty() && requests.iter().all(|r| r.follow);
        if !only_following && let Some(w) = &self.window {
            w.set_minimized(false);
            w.focus_window();
        }
        self.caret_reset();
    }

    /// "Edit in mdedit" on the viewer's tab of a document that has no file: its tab here is
    /// shown, with the caret at the line. Nothing happens when no such document is open (it
    /// was closed, or it was another run's).
    fn handed_untitled(&mut self, request: &Request) {
        let Some(doc) = request.doc.as_deref() else {
            return;
        };
        let tabs = &self.docs.tabs;
        let found = (tabs.iter()).position(|d| d.path.is_none() && link::doc_name(d.id) == doc);
        let Some(index) = found else {
            return;
        };
        if !request.follow {
            self.docs.activate(index);
            self.ui.find_focused = false;
        }
        if let Some(line) = request.line
            && self.docs.active() == Some(index)
        {
            self.docs
                .go_to(line as usize, request.column.map_or(1, |c| c as usize));
        }
    }

    /// When a link ended since the last call, in whatever way, the open menus are listed again
    /// ([`relist_preview_menus`](Self::relist_preview_menus)).
    pub(super) fn follow_links(&mut self) {
        if self.docs.links.take_ended() {
            self.relist_preview_menus();
        }
    }

    /// The open menus that list "Preview in mdview" (the Preview button's menu, a tab's menu)
    /// list it again, in place: the links changed while they were open (the viewer was found
    /// gone), and a check mark or a "Stop the preview" that stays would say a preview runs when
    /// choosing the item starts one.
    pub(super) fn relist_preview_menus(&mut self) {
        if let Some(popup) = self.ui.popup.take() {
            self.ui.popup = self.relisted(popup);
        }
    }

    /// `popup` and its visible submenu listed again. A menu with a different row count is
    /// closed: its rows were laid out for the old listing. A child opened later is listed
    /// from current state by `with_popup_transition`.
    fn relisted(&self, mut popup: Popup) -> Option<Popup> {
        if popup.sub_kind() == Some(PopupKind::View) {
            let items = overlays::view_menu(&self.docs, &self.ui, 0.0, 0.0, false).items;
            if let Some(sub) = popup.sub_mut() {
                if sub.items.len() == items.len() {
                    sub.items = items;
                } else {
                    popup.key(&crate::keys::KeyName::Left);
                }
            }
        }
        let items = match popup.kind {
            PopupKind::View => overlays::view_menu(&self.docs, &self.ui, 0.0, 0.0, false).items,
            PopupKind::Preview => overlays::preview_menu(&self.docs, 0.0, 0.0, false).items,
            PopupKind::Tab(i) => overlays::tab_menu(&self.docs, i, 0.0, 0.0).items,
            _ => return Some(popup),
        };
        if items.len() != popup.root().items.len() {
            return None;
        }
        // Same items in the same rows: only the check marks differ.
        popup.root_mut().items = items;
        Some(popup)
    }

    /// The window has the keyboard again. mdview may have been installed or removed meanwhile,
    /// or the viewer a preview follows closed while this window was away (that is asked off
    /// this thread: [`link::Links::check`]).
    pub(super) fn focus_gained(&mut self) {
        if self.settled {
            self.look_for_viewer();
        }
        self.docs.links.check(Instant::now());
        // High contrast keeps the menus opaque; read here, not at launch.
        self.ask_high_contrast();
        self.caret_reset();
        // Back from another program, which may have changed the notes: their times again.
        self.library_times_refresh();
    }

    /// Reads the system's high contrast on a thread of its own, which wakes the window with it
    /// (`Wake::HighContrast`): on Linux the read asks the settings portal and may wait half a
    /// second for it, which the window's thread must not (the review of #49, F6). Until the
    /// answer comes the last value read holds. One read at a time.
    pub(super) fn ask_high_contrast(&mut self) {
        use std::sync::atomic::Ordering;
        if self.high_contrast_asking.swap(true, Ordering::AcqRel) {
            return;
        }
        let (read, asking, wake) = (
            self.high_contrast_read,
            self.high_contrast_asking.clone(),
            self.docs.waker(),
        );
        let spawned = std::thread::Builder::new()
            .name("high-contrast".into())
            .spawn(move || {
                let on = read();
                asking.store(false, Ordering::Release);
                wake(Wake::HighContrast(on));
            });
        if spawned.is_err() {
            self.high_contrast_asking.store(false, Ordering::Release);
        }
    }

    /// The system's high contrast, as read off this thread: the menus opened from now on follow
    /// it. One open meanwhile, frosted or not by the old value, closes.
    pub(super) fn high_contrast_came(&mut self, on: bool) {
        if crate::ui::high_contrast() != on {
            crate::ui::set_high_contrast(on);
            self.close_popup();
        }
    }

    /// Moves and resizes the window to `rect` (physical screen px), or says it cannot be done.
    pub(super) fn place(&mut self, rect: Rect) {
        if let Some(w) = &self.window
            && !place::set(w, rect)
        {
            self.docs.set_toast(strings::NO_PLACING);
        }
    }

    /// "Preview in mdview": shows the active file in the viewer at the caret's line and links the
    /// document, so the viewer follows the caret; or, for a linked document, ends the link.
    /// `side_by_side` also puts this window on the left half of its screen and the viewer's on the
    /// right, and always opens (the viewer comes to the file again). A document that has no file
    /// yet is shown from its text: see [`preview_untitled`](Self::preview_untitled).
    pub(super) fn preview(&mut self, side_by_side: bool) {
        let Some(doc) = self.docs.active_doc() else {
            return;
        };
        let (id, path) = (doc.id, doc.path.clone());
        if !side_by_side && self.docs.links.contains(id) {
            self.docs.links.unlink(id);
            return;
        }
        // Side by side already, with this document previewed: the command gives the arrangement
        // up. The windows go back to where they were and the preview goes on.
        if side_by_side && self.docs.links.contains(id) && self.side_by_side() {
            self.end_side_by_side();
            return;
        }
        let ready = self.docs.active_ready();
        let line = ready.map(|r| r.buffer.line_of(r.view.sel.caret) as u32 + 1);
        let too_large = ready.is_some_and(|r| r.buffer.len_bytes() > sister::MAX_TEXT);
        let Some(path) = path else {
            self.preview_untitled(id, too_large, side_by_side);
            return;
        };
        let mut request = Request {
            line,
            from: Some(link::FROM.into()),
            ..Request::new(&path)
        };
        if side_by_side {
            request.place = self.tile_left();
        }
        match open_viewer(&request) {
            Ok(()) => {
                (self.docs.links).link(id, path.into(), line, None, Instant::now());
                self.docs.links.start(self.docs.waker());
                if too_large && self.docs.prefs.live_preview {
                    self.docs.set_toast(strings::PREVIEW_TOO_LARGE);
                }
            }
            Err(text) => self.docs.set_toast(&text),
        }
    }

    /// "Preview in mdview" for the active document `id`, which has no file. The viewer cannot
    /// read it, so it is started bare (or, running, comes to the front) and the link's first
    /// update hands it the text and asks for a tab named like this one, placed on the right half
    /// when `side_by_side`. The text then goes at every change whatever "Live preview while
    /// typing" says, since there is no saved file to show instead. A document over the cap is
    /// not previewed until it is saved.
    fn preview_untitled(&mut self, id: DocId, too_large: bool, side_by_side: bool) {
        if too_large {
            self.docs.set_toast(strings::PREVIEW_UNSAVED_TOO_LARGE);
            return;
        }
        let Some(title) = self.docs.active_doc().map(|d| d.name()) else {
            return;
        };
        let start = Request {
            from: Some(link::FROM.into()),
            ..Request::default()
        };
        match open_viewer(&start) {
            Ok(()) => {
                let place = side_by_side.then(|| self.tile_left()).flatten();
                let opening = link::Opening { place };
                (self.docs.links).link_untitled(id, title, opening, Instant::now());
                self.docs.links.start(self.docs.waker());
            }
            Err(text) => self.docs.set_toast(&text),
        }
    }

    /// Puts this window on the left half of its screen and returns the right half; where the
    /// desktop does not let a window be placed, says so and returns nothing.
    fn tile_left(&mut self) -> Option<Rect> {
        let window = self.window.clone();
        let tiling = &mut self.tiling;
        let right = window
            .as_ref()
            .and_then(|w| tiled(place::work_area(w), |left| tiling.set(w, left)));
        if right.is_none() {
            self.docs.set_toast(strings::PREVIEW_TILING);
        }
        self.docs.links.side_by_side = right.is_some();
        right
    }

    /// The bar's Preview button and the menus' check mark read `links.side_by_side`: it is made
    /// to agree with what a click finds ([`side_by_side`](Self::side_by_side)) here, with the
    /// bar's state before the frame is laid out, not while it is drawn. Nothing is asked while
    /// no arrangement is marked.
    pub(super) fn sync_side_by_side(&mut self) {
        if self.docs.links.side_by_side {
            self.side_by_side();
        }
    }

    /// Whether this window is where "Preview side by side" put it. A window the user has moved
    /// since is no longer part of an arrangement.
    pub(super) fn side_by_side(&mut self) -> bool {
        let window = self.window.clone();
        let still = window.is_some_and(|w| self.tiling.before(&w).is_some());
        self.docs.links.side_by_side &= still;
        still
    }

    /// The side-by-side arrangement is over: this window goes back to where it was before,
    /// unless the user has moved it since, and the viewer is told to do the same with its own.
    /// The viewer is told off this thread: a send waits for the answer.
    pub(super) fn end_side_by_side(&mut self) {
        if let Some(w) = self.window.clone() {
            self.tiling.restore(&w);
        } else {
            self.tiling.forget();
        }
        self.docs.links.side_by_side = false;
        std::thread::spawn(|| {
            sister::send(link::VIEWER, &unplace_request());
        });
    }
}

/// The request that asks the viewer to put its window back where it was.
pub(super) fn unplace_request() -> Request {
    Request {
        unplace: true,
        from: Some(link::FROM.into()),
        ..Request::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::files_tests::{app, open_now, scratch};
    use super::*;
    use crate::commands::CommandId as C;
    use mdedit_core::Position;
    use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};

    #[cfg(windows)]
    #[test]
    fn native_startup_uses_focus_for_its_first_caret_deadline() {
        use std::os::windows::process::CommandExt;
        use winit::{
            application::ApplicationHandler,
            event_loop::{ActiveEventLoop, EventLoop},
            platform::windows::EventLoopBuilderExtWindows,
            window::WindowId,
        };
        const CHILD: &str = "MDEDIT_R5_NATIVE_STARTUP_TEST";

        if std::env::var_os(CHILD).is_none() {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .env(CHILD, "1")
                .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
                .args([
                    "--exact",
                    "app::handoff::tests::native_startup_uses_focus_for_its_first_caret_deadline",
                    "--nocapture",
                ])
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{}",
                String::from_utf8_lossy(&child.stderr)
            );
            return;
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            std::process::exit(2);
        });

        struct FirstFrame;
        impl ApplicationHandler<Wake> for FirstFrame {
            fn resumed(&mut self, event_loop: &ActiveEventLoop) {
                for focused in [true, false] {
                    let mut a = app();
                    a.args.behind = true;
                    a.args.no_session = true;
                    // Both test windows stay behind. Supply the two native focus values
                    // to the resume route before it schedules its first frame.
                    crate::app::TEST_STARTUP_FOCUS.set(Some(focused));
                    let before = Instant::now();
                    a.resumed(event_loop);
                    assert!(a.window.is_some(), "the native window started");
                    assert_eq!(a.focused, focused);
                    let blink = std::time::Duration::from_millis(500);
                    match a.ui.caret_due {
                        Some(deadline) => {
                            assert!(focused);
                            assert!((before + blink..=Instant::now() + blink).contains(&deadline));
                        }
                        None => assert!(!focused),
                    }
                }
                // Win32 event-loop TLS must not be torn down on a reusable test-harness
                // thread. This child owns the loop and ends after observing both frames.
                std::process::exit(0);
            }

            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }

        EventLoop::<Wake>::with_user_event()
            .with_any_thread(true)
            .build()
            .unwrap()
            .run_app(&mut FirstFrame)
            .unwrap();
        panic!("the test window never resumed");
    }

    #[test]
    fn first_input_startup_schedules_a_caret_only_for_a_focused_window() {
        let now = Instant::now();
        let blink = std::time::Duration::from_millis(500);
        for focused in [true, false] {
            let mut a = app();
            a.docs
                .links
                .link(1, PathBuf::from("/linked.md").into(), Some(1), None, now);
            let mut queried = false;
            a.start_window_input(focused, now, || {
                queried = true;
                Some(blink)
            });
            assert_eq!(queried, focused);
            assert_eq!(a.focused, focused);
            assert_eq!(a.ui.caret_due, focused.then_some(now + blink));
            if !focused {
                a.ui.caret_due = Some(now);
                let before = a.ui.caret_on;
                a.timers(now);
                assert_eq!(a.ui.caret_on, before);
                assert!(a.ui.caret_due.is_none());
            }
        }
    }

    #[test]
    fn the_viewer_giving_up_side_by_side_ends_it_here_and_opens_nothing() {
        let mut a = app();
        a.docs.links.side_by_side = true;
        let tabs = a.docs.tabs.len();
        // What the viewer sends: a live update with no file and no line.
        let message = unplace_request().encode("mdedit");
        let lines = message.lines().skip(1).take_while(|l| !l.is_empty());
        let requests = Request::parse(lines);
        assert!(requests.len() == 1 && requests[0].unplace && requests[0].follow);
        a.handed_over(requests);
        assert!(!a.docs.links.side_by_side);
        assert_eq!(a.docs.tabs.len(), tabs, "nothing was opened");
        // And what this window sends says who it is from.
        assert_eq!(unplace_request().from.as_deref(), Some("mdedit"));
    }

    #[test]
    fn the_halves_cover_the_screen_and_the_viewer_gets_the_right_one() {
        let area = Rect {
            x: -1920,
            y: 24,
            w: 1921,
            h: 1056,
        };
        let mut left = None;
        let right = tiled(Some(area), |r| {
            left = Some(r);
            true
        })
        .unwrap();
        let left = left.unwrap();
        // The odd pixel goes to the right; together they are the whole area, side by side.
        assert_eq!(left, Rect { w: 960, ..area });
        assert_eq!(
            right,
            Rect {
                x: -960,
                w: 961,
                ..area
            }
        );
        assert_eq!(left.x + left.w as i32, right.x);
        // A desktop that cannot place the window, or a window with no screen known: no right half.
        assert_eq!(tiled(Some(area), |_| false), None);
        assert_eq!(tiled(None, |_| true), None);
    }

    /// A file of 300 numbered lines, "line 1" to "line 300".
    fn file(dir: &Path, name: &str) -> PathBuf {
        let text: String = (1..=300).map(|n| format!("line {n}\n")).collect();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn at(line: u32, col: u32) -> Request {
        Request {
            line: Some(line),
            column: Some(col),
            ..Request::default()
        }
    }

    fn caret(a: &App) -> Position {
        let r = a.docs.active_ready().unwrap();
        r.buffer.position(r.view.sel.caret)
    }

    /// The first and the last line the active document shows.
    fn shown(a: &App) -> (f64, f64) {
        let v = &a.docs.active_ready().unwrap().view;
        (v.top, v.top + v.view_lines)
    }

    #[test]
    fn a_request_opens_the_file_and_puts_the_caret_where_goto_does() {
        let dir = scratch("hand-open");
        let (a_md, b_md) = (file(&dir, "a.md"), file(&dir, "b.md"));
        let mut a = app();
        open_now(&mut a, &a_md);
        // Another file, line and column: the tab opens, the caret is there and in view.
        a.handed_over(vec![Request {
            path: b_md.clone(),
            ..at(150, 4)
        }]);
        assert_eq!(a.docs.tabs.len(), 2);
        a.docs
            .wait_load(Instant::now() + Duration::from_secs(5), None, false);
        let path = a.docs.active_doc().unwrap().path.clone().unwrap();
        assert_eq!(path, canonical_or_absolute(&b_md));
        assert_eq!(caret(&a), Position { line: 149, col: 3 });
        let (top, end) = shown(&a);
        assert!(top < 149.0 && 149.0 < end - 1.0, "{top} {end}");
        // The file that is open already is switched to; a line past the end goes to the last.
        a.handed_over(vec![Request {
            path: a_md.clone(),
            ..at(9999, 1)
        }]);
        assert_eq!(a.docs.tabs.len(), 2);
        assert_eq!(
            a.docs.active_doc().unwrap().path,
            Some(canonical_or_absolute(&a_md))
        );
        assert_eq!(caret(&a).line, 300);
        // A request without a line only opens.
        let before = caret(&a);
        a.handed_over(vec![Request::new(&b_md)]);
        assert_eq!(
            a.docs.active_doc().unwrap().path,
            Some(canonical_or_absolute(&b_md))
        );
        assert_eq!(caret(&a), Position { line: 149, col: 3 });
        assert_ne!(before, caret(&a));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_still_being_read_gets_the_caret_when_it_is() {
        let dir = scratch("hand-wait");
        let path = file(&dir, "a.md");
        let mut a = app();
        a.handed_over(vec![Request {
            path: path.clone(),
            ..at(250, 2)
        }]);
        // Nothing to move yet, or already read: either way the caret ends up there.
        a.docs
            .wait_load(Instant::now() + Duration::from_secs(5), None, false);
        assert_eq!(caret(&a), Position { line: 249, col: 1 });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_live_update_only_moves_the_caret_of_the_file_that_is_showing() {
        let dir = scratch("hand-follow");
        let (a_md, b_md) = (file(&dir, "a.md"), file(&dir, "b.md"));
        let mut a = app();
        open_now(&mut a, &a_md);
        let b = open_now(&mut a, &b_md);
        let follow = |path: &Path, line| Request {
            follow: true,
            path: path.to_path_buf(),
            ..at(line, 1)
        };
        a.handed_over(vec![follow(&b_md, 40)]);
        assert_eq!(caret(&a).line, 39);
        // Not the active tab: nothing moves and nothing switches. Not open: nothing opens.
        a.handed_over(vec![follow(&a_md, 90), follow(&dir.join("c.md"), 3)]);
        assert_eq!(caret(&a).line, 39);
        assert_eq!(a.docs.active(), Some(b));
        assert_eq!(a.docs.tabs.len(), 2);
        let first = a.docs.tabs[0].ready().unwrap();
        assert_eq!(first.view.sel.caret, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_a_same_file_split_the_pane_with_the_keyboard_moves() {
        let dir = scratch("hand-split");
        let path = file(&dir, "a.md");
        let mut a = app();
        open_now(&mut a, &path);
        a.command(C::ShowInOtherPane);
        let other = |a: &App| {
            a.docs
                .active_ready()
                .unwrap()
                .twin
                .as_ref()
                .unwrap()
                .sel
                .caret
        };
        a.handed_over(vec![Request {
            path: path.clone(),
            ..at(100, 1)
        }]);
        assert_eq!(caret(&a).line, 99);
        assert_eq!(other(&a), 0);
        // The keyboard goes to the other pane: that one moves now, the first stays.
        a.command(C::FocusOther);
        a.handed_over(vec![Request {
            path: path.clone(),
            ..at(200, 1)
        }]);
        assert_eq!(caret(&a).line, 199);
        let r = a.docs.active_ready().unwrap();
        assert_eq!(r.buffer.position(other(&a)).line, 99);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_arrives_over_the_instance_port() {
        let dir = scratch("hand-port");
        let path = file(&dir, "a.md");
        let settings = dir.join("settings.ini");
        let mut a = app();
        a.incoming = mdshared_app::single::listen_requests_waking("mdedit", &settings, || {});
        assert!(a.incoming.is_some());
        // What a second launch of `mdedit --goto 20:2 --from mdview a.md` sends.
        let launch = Args::parse(
            ["--goto", "20:2", "--from", "mdview", path.to_str().unwrap()].map(String::from),
        );
        let sent = launch
            .requests()
            .iter()
            .all(|r| mdshared_app::single::forward_request("mdedit", &settings, r));
        assert!(sent);
        // The viewer's own request, with a place.
        let rect = Rect {
            x: 0,
            y: 0,
            w: 800,
            h: 600,
        };
        let viewer = Request {
            line: Some(30),
            place: Some(rect),
            from: Some("mdview".into()),
            ..Request::new(&path)
        };
        assert!(mdshared_app::single::forward_request(
            "mdedit", &settings, &viewer
        ));
        // A live update does not open anything that is not open.
        let nothing = Request {
            follow: true,
            ..Request::new(dir.join("other.md"))
        };
        assert!(mdshared_app::single::forward_request(
            "mdedit", &settings, &nothing
        ));
        let received: Vec<Request> = a.incoming.as_ref().unwrap().try_iter().collect();
        assert_eq!(received.len(), 2, "the file that is not there is skipped");
        assert_eq!(received[0].line, Some(20));
        assert_eq!(received[0].column, Some(2));
        assert_eq!(received[0].from.as_deref(), Some("mdview"));
        assert_eq!(received[1].place, Some(rect));
        a.handed_over(received);
        a.docs
            .wait_load(Instant::now() + Duration::from_secs(5), None, false);
        // The last request wins; with no window there is nothing to place or raise.
        assert_eq!(caret(&a).line, 29);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_handed_to_the_running_window_becomes_its_folder() {
        let dir = scratch("hand-folder");
        let sub = dir.join("proj");
        std::fs::create_dir_all(&sub).unwrap();
        let settings = dir.join("settings.ini");
        let mut a = app();
        a.incoming = mdshared_app::single::listen_requests_waking("mdedit", &settings, || {});
        assert!(a.docs.folder.is_none() && !a.ui.panes.files);
        // `mdedit proj`, and `mdedit --folder proj` (which goes over as one more path).
        let launch = Args::parse(["proj"].map(|p| sub.join("..").join(p).display().to_string()));
        assert!(mdshared_app::single::forward(
            "mdedit",
            &settings,
            &launch.files
        ));
        let received: Vec<Request> = a.incoming.as_ref().unwrap().try_iter().collect();
        assert_eq!(received.len(), 1);
        a.handed_over(received);
        assert_eq!(a.docs.folder, Some(canonical_or_absolute(&sub)));
        assert!(a.ui.panes.files, "the Files pane shows it");
        assert!(a.docs.tabs.is_empty(), "and no tab is made of the folder");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stand-in for mdview: a script that writes the arguments it was started with.
    #[cfg(unix)]
    fn stand_in(dir: &Path) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let (script, record) = (dir.join("mdview.sh"), dir.join("args.txt"));
        let text = format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done >> '{}'\n",
            record.display()
        );
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (script, record)
    }

    #[cfg(unix)]
    fn recorded(record: &Path, lines: usize) -> Vec<String> {
        for _ in 0..500 {
            let text = std::fs::read_to_string(record).unwrap_or_default();
            if text.lines().count() >= lines {
                return text.lines().map(String::from).collect();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::read_to_string(record)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn preview_starts_the_viewer_at_the_caret_and_links_the_document() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-preview");
        let path = file(&dir, "a.md");
        let (script, record) = stand_in(&dir);
        // SAFETY: no other test reads or writes these variables.
        unsafe {
            std::env::set_var("MD_SISTER_MDVIEW", &script);
            std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", dir.join("none.ini"));
        }
        let mut a = app();
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        a.docs.go_to(77, 1);
        a.command(C::PreviewInViewer);
        let canonical = canonical_or_absolute(&path).display().to_string();
        assert_eq!(
            recorded(&record, 5),
            ["--line", "77", "--from", "mdedit", &canonical]
        );
        assert!(a.docs.links.contains(id));
        assert!(
            crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // The Preview button's arrow offers to stop it, as a command with no tick (issue #7).
        let menu = crate::overlays::preview_menu(&a.docs, 0.0, 0.0, false);
        let item = menu
            .items
            .iter()
            .find(|it| it.id == Act::Cmd(C::PreviewInViewer));
        assert!(item.is_some_and(|it| {
            it.label == "&Stop the preview in mdview" && !it.checked && it.enabled
        }));
        // The same command again stops the link and starts nothing.
        a.command(C::PreviewInViewer);
        assert!(!a.docs.links.contains(id) && a.docs.links.is_empty());
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(recorded(&record, 5).len(), 5);
        // With mdview chosen for it, the Preview button starts the viewer, and stops it.
        a.docs.prefs.preview_mode = mdedit_core::prefs::PreviewMode::Viewer;
        a.activate(crate::ui::Hit::Bar(crate::ui::BarItem::Preview));
        assert!(a.docs.links.contains(id) && a.preview.is_none());
        let r = recorded(&record, 10);
        assert_eq!(r[5..], r[..5]);
        a.activate(crate::ui::Hit::Bar(crate::ui::BarItem::Preview));
        assert!(a.docs.links.is_empty());
        a.docs.prefs.preview_mode = mdedit_core::prefs::PreviewMode::Window;
        // Side by side with no window to measure: the viewer is started without a place, and
        // the hint says what to do instead.
        a.command(C::PreviewSideBySide);
        assert_eq!(recorded(&record, 15).len(), 15);
        assert!(!recorded(&record, 15).contains(&"--place".to_string()));
        assert!(a.docs.links.contains(id));
        // A tab that closes ends its link at the next pass; with nothing linked a pass does
        // nothing and asks for no timer.
        a.docs.close(i, None);
        assert_eq!(a.docs.link_poll(Instant::now()), None);
        assert!(a.docs.links.is_empty());
        // A viewer that listens: the text follows the edits, the line alone follows the caret,
        // and ending the link tells the viewer to go back to the file.
        let viewer = dir.join("viewer.ini");
        let rx = mdshared_app::single::listen_requests_waking("mdview", &viewer, || {}).unwrap();
        // SAFETY: as above.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", &viewer) };
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.contains(id));
        let t0 = Instant::now();
        let later = |s: u64| t0 + Duration::from_secs(s);
        let got = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let quiet = || rx.recv_timeout(Duration::from_millis(300)).is_err();
        // Nothing is sent for a document that was not touched.
        assert_eq!(a.docs.link_poll(later(1)), None);
        assert!(quiet());
        // Moving the caret in it sends the line alone: nothing is unsaved, so the viewer keeps
        // showing the file (no live text, no live dot).
        a.docs.go_to(5, 1);
        a.docs.link_poll(later(1) + Duration::from_millis(500));
        let r = got();
        assert_eq!((r.text, r.line, r.live_off), (None, Some(5), false));
        assert!(quiet());
        a.docs.go_to(1, 1);
        a.docs.link_poll(later(1) + Duration::from_millis(800));
        assert_eq!(got().line, Some(1));
        a.docs.edit(crate::docs::EditOp::Insert("EDITED "), None);
        a.docs.link_poll(later(2));
        let r = got();
        let now_text = a.docs.active_ready().unwrap().buffer.rope().to_string();
        assert!(r.follow && r.text.as_deref() == Some(now_text.as_str()));
        assert!(now_text.starts_with("EDITED line 1") && r.line == Some(1));
        // Looking again at the same text sends nothing; a caret move sends the line alone.
        a.docs.link_poll(later(3));
        assert!(quiet());
        a.docs.go_to(10, 1);
        a.docs.link_poll(later(4));
        let r = got();
        assert_eq!((r.text, r.line), (None, Some(10)));
        // The setting off ends the live text; on again, the next change brings it back.
        a.docs.prefs.live_preview = false;
        a.docs.link_poll(later(5));
        assert!(got().live_off);
        assert_eq!(got().line, Some(10));
        a.docs.prefs.live_preview = true;
        a.docs.edit(crate::docs::EditOp::Insert("AGAIN "), None);
        a.docs.link_poll(later(6));
        assert!(got().text.is_some_and(|t| t.contains("AGAIN line 10")));
        // Undoing back to the saved text ends the live text, once; the caret then moves with
        // the line alone.
        assert!(a.docs.edit(crate::docs::EditOp::Undo, None));
        assert!(a.docs.edit(crate::docs::EditOp::Undo, None));
        assert!(!a.docs.active_doc().unwrap().modified());
        a.docs.link_poll(later(7) - Duration::from_millis(500));
        assert!(got().live_off);
        assert!(got().follow);
        a.docs.link_poll(later(7));
        assert!(quiet());
        a.docs.go_to(12, 1);
        a.docs.link_poll(later(7) + Duration::from_millis(500));
        let r = got();
        assert_eq!((r.text, r.line, r.live_off), (None, Some(12), false));
        // A tab that closes, like the command, ends the live text (none is live now: nothing
        // is sent but the end of the link).
        a.docs.edit(crate::docs::EditOp::Insert("Z"), None);
        a.docs.link_poll(later(8));
        assert!(got().text.is_some());
        a.docs.close(i, None);
        a.docs.link_poll(later(9));
        assert!(got().live_off);
        assert!(a.docs.links.is_empty());
        // A document over the cap is previewed from the file: said once, and no text is sent.
        let big = dir.join("big.md");
        std::fs::write(&big, "word\n".repeat(sister::MAX_TEXT / 5 + 10)).unwrap();
        let i = open_now(&mut a, &big);
        a.command(C::PreviewInViewer);
        assert_eq!(
            a.docs.toast(Instant::now()),
            Some(strings::PREVIEW_TOO_LARGE)
        );
        a.docs.edit(crate::docs::EditOp::Insert("x"), None);
        a.docs.go_to(5, 1);
        a.docs.link_poll(later(8));
        let r = got();
        assert_eq!((r.text, r.line), (None, Some(5)));
        a.command(C::PreviewInViewer);
        assert!(quiet(), "nothing was live, so nothing to end");
        a.docs.close(i, None);
        // No viewer installed: the reason is the toast, and nothing is linked.
        let bare = dir.join("bare");
        std::fs::create_dir_all(&bare).unwrap();
        let (path_was, data_was) = (std::env::var_os("PATH"), std::env::var_os("XDG_DATA_HOME"));
        // SAFETY: as above.
        unsafe {
            std::env::remove_var("MD_SISTER_MDVIEW");
            std::env::set_var("PATH", &bare);
            std::env::set_var("XDG_DATA_HOME", &bare);
        }
        let i = open_now(&mut a, &path);
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.is_empty());
        assert_eq!(
            a.docs.toast(Instant::now()),
            Some("mdview is not installed")
        );
        assert!(a.docs.tabs[i].path.is_some());
        // SAFETY: as above.
        unsafe {
            std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS");
            if let Some(v) = path_was {
                std::env::set_var("PATH", v);
            }
            match data_was {
                Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                None => std::env::remove_var("XDG_DATA_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_preview_commands_are_listed_for_markdown_and_work_without_a_file() {
        let dir = scratch("hand-menus");
        let (md, rs) = (file(&dir, "a.md"), file(&dir, "b.rs"));
        let mut a = app();
        let (m, r) = (open_now(&mut a, &md), open_now(&mut a, &rs));
        let listed = |a: &App, i: usize| {
            crate::overlays::tab_menu(&a.docs, i, 0.0, 0.0)
                .items
                .iter()
                .any(|it| it.id == Act::TabCmd(C::PreviewInViewer, i))
        };
        // Markdown lists them; another language does not, though the commands work for it.
        assert!(listed(&a, m) && !listed(&a, r));
        assert!(crate::palette::enabled(
            C::PreviewInViewer,
            &a.docs,
            &a.ui,
            false
        ));
        // Linked, a file of any language lists it, so that it can be stopped.
        let id = a.docs.tabs[r].id;
        a.docs
            .links
            .link(id, rs.clone().into(), None, None, Instant::now());
        assert!(listed(&a, r));
        // A document that has no file can be previewed too (its text is sent), and the menus
        // list the commands for it: it has no name to tell its kind by.
        let u = a.docs.new_untitled();
        assert!(crate::palette::enabled(
            C::PreviewInViewer,
            &a.docs,
            &a.ui,
            false
        ));
        assert!(listed(&a, u));
        let id = a.docs.tabs[u].id;
        (a.docs.links).link_untitled(
            id,
            "Untitled 1".into(),
            link::Opening::default(),
            Instant::now(),
        );
        // Linked, the item offers to stop it, with no tick (issue #7).
        let item = crate::overlays::tab_menu(&a.docs, u, 0.0, 0.0)
            .items
            .into_iter()
            .find(|it| it.id == Act::TabCmd(C::PreviewInViewer, u));
        assert!(item.is_some_and(|it| it.enabled && !it.checked && it.label.starts_with("Sto&p")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A stand-in for the viewer's window: its settings file, and what it is sent.
    fn viewer(dir: &Path) -> std::sync::mpsc::Receiver<Request> {
        let settings = dir.join("viewer.ini");
        let rx = mdshared_app::single::listen_requests_waking("mdview", &settings, || {}).unwrap();
        // SAFETY: the tests that set these variables do not run at the same time (one at a time
        // by `SISTER_ENV`), and nothing else reads them.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", &settings) };
        rx
    }

    /// The tests that point the sister variables somewhere take this first.
    static SISTER_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_document_without_a_file_is_previewed_from_its_text_and_becomes_its_file() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-untitled");
        let rx = viewer(&dir);
        let got = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let quiet = || rx.recv_timeout(Duration::from_millis(300)).is_err();
        let mut a = app();
        let u = a.docs.new_untitled();
        let id = a.docs.tabs[u].id;
        a.docs
            .edit(crate::docs::EditOp::Insert("# Notes\n\ntext"), None);
        // The link itself, as the command makes it once the viewer was started (starting it
        // is `preview_starts_the_viewer...`'s to show, where a stand-in can be run).
        let t0 = Instant::now();
        let later = |ms: u64| t0 + Duration::from_millis(ms);
        (a.docs.links).link_untitled(id, "Untitled 1".into(), link::Opening::default(), t0);
        a.docs.links.start(a.docs.waker());
        assert!(
            crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // The first pass shows it: the text, the name, the caret's line, and no path.
        assert_eq!(a.docs.link_poll(t0), None);
        let r = got();
        assert!(r.open && !r.follow && r.path.as_os_str().is_empty());
        assert_eq!(r.doc, Some(link::doc_name(id)));
        assert_eq!(r.title.as_deref(), Some("Untitled 1"));
        assert_eq!(
            (r.text.as_deref(), r.line),
            (Some("# Notes\n\ntext"), Some(3))
        );
        // Typing sends the text, with the setting off as well: there is no file to show.
        a.docs.prefs.live_preview = false;
        a.docs.edit(crate::docs::EditOp::Insert(" more"), None);
        a.docs.link_poll(later(500));
        let r = got();
        assert!(r.follow && !r.open && r.doc.is_some());
        assert_eq!(r.text.as_deref(), Some("# Notes\n\ntext more"));
        // The caret alone sends the line alone.
        a.docs.go_to(1, 1);
        a.docs.link_poll(later(1000));
        let r = got();
        assert_eq!((r.text, r.line, r.doc.is_some()), (None, Some(1), true));
        // Undone to empty it is still sent: an empty document is what the viewer shows.
        while a.docs.edit(crate::docs::EditOp::Undo, None) {}
        assert!(!a.docs.active_doc().unwrap().modified());
        a.docs.link_poll(later(1500));
        assert_eq!(got().text.as_deref(), Some(""));
        a.docs.edit(crate::docs::EditOp::Insert("# Saved\n"), None);
        a.docs.link_poll(later(2000));
        assert_eq!(got().text.as_deref(), Some("# Saved\n"));
        // Saved: the viewer is told which file the document is now, and the link is the
        // file's, so the caret's line follows without text (nothing is unsaved).
        let path = dir.join("saved.md");
        a.docs.save_as(u, &path, None, false).unwrap();
        let path = canonical_or_absolute(&path);
        a.docs.link_poll(later(2500));
        let r = got();
        assert_eq!(
            (r.path.clone(), r.doc),
            (path.clone(), Some(link::doc_name(id)))
        );
        assert!(r.follow && r.text.is_none() && !r.live_off);
        let r = got();
        assert_eq!((r.path, r.doc, r.text, r.line), (path, None, None, Some(2)));
        assert!(a.docs.links.contains(id) && quiet());
        // The link of a file ends as it always did: nothing is live, nothing is said.
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.is_empty() && quiet());
        // A second document, closed without saving: the viewer is told its text is over.
        let v = a.docs.new_untitled();
        let id = a.docs.tabs[v].id;
        (a.docs.links).link_untitled(
            id,
            "Untitled 1".into(),
            link::Opening::default(),
            later(3000),
        );
        a.docs.links.start(a.docs.waker());
        a.docs.link_poll(later(3000));
        assert!(got().open);
        a.docs.close(v, None);
        a.docs.link_poll(later(3500));
        let r = got();
        assert!(r.live_off && r.doc == Some(link::doc_name(id)));
        assert!(a.docs.links.is_empty());
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_viewer_asks_for_the_document_without_a_file_by_its_name() {
        let mut a = app();
        let dir = scratch("hand-doc");
        let file = file(&dir, "a.md");
        let u = a.docs.new_untitled();
        let id = a.docs.tabs[u].id;
        a.docs
            .edit(crate::docs::EditOp::Insert("one\ntwo\nthree\n"), None);
        let f = open_now(&mut a, &file);
        assert_eq!(a.docs.active(), Some(f));
        // "Edit in mdedit" on the viewer's tab of it: the tab is shown, the caret is there.
        let ask = Request {
            line: Some(2),
            from: Some("mdview".into()),
            ..Request::document(link::doc_name(id), "Untitled 1")
        };
        a.handed_over(vec![ask.clone()]);
        assert_eq!(a.docs.active(), Some(u));
        assert_eq!(caret(&a).line, 1);
        // A document that is not open here (closed, or another run's) opens nothing.
        a.docs.activate(f);
        let other = Request::document(link::doc_name(id + 1000), "Untitled 9");
        a.handed_over(vec![other]);
        assert_eq!((a.docs.active(), a.docs.tabs.len()), (Some(f), 2));
        // Once it has a file its old name is nobody's.
        let path = dir.join("saved.md");
        a.docs.save_as(u, &path, None, false).unwrap();
        a.handed_over(vec![ask]);
        assert_eq!(a.docs.active(), Some(f));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shortcut_is_free() {
        use crate::keys::{Key, KeyName, Mods};
        let both = Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        };
        // Ctrl+Shift+V is plain paste since issue #8; the preview took Ctrl+Shift+L.
        let key = Key::Name(KeyName::Char('v'));
        assert_eq!(
            crate::keys::command_for(&Key::Name(KeyName::Char('l')), both),
            Some(C::PreviewInViewer)
        );
        assert_eq!(crate::keys::command_for(&key, both), Some(C::PastePlain));
        let ctrl = Mods {
            ctrl: true,
            ..Mods::default()
        };
        assert_eq!(crate::keys::command_for(&key, ctrl), Some(C::Paste));
    }

    /// What one edit costs the UI thread while a live preview is on: the pass over the links
    /// (`link_poll`), which takes a snapshot of the rope (a clone that shares its nodes) and puts
    /// it in the courier's slot (a mutex and a condition variable). Not run with the others: it
    /// sets the sister's settings variable and prints microseconds.
    ///
    ///   cargo test --release -p mdedit live_send_cost -- --ignored --nocapture --test-threads=1
    #[test]
    #[ignore = "timing; prints the cost of the live preview's send path"]
    fn live_send_cost_on_the_ui_thread() {
        let dir = scratch("hand-cost");
        let path = dir.join("big.md");
        // About 200 KB in 8,400 lines.
        let text: String = (1..=8400)
            .map(|n| format!("line number {n:05} ....\n"))
            .collect();
        assert!(text.len() > 190_000);
        std::fs::write(&path, &text).unwrap();
        // A listener stands in for the viewer, so the sends are real (and nothing reaches a real
        // viewer). SAFETY: this test runs alone (ignored by default), nothing else reads the
        // variable.
        let viewer = dir.join("viewer.ini");
        let rx = mdshared_app::single::listen_requests_waking("mdview", &viewer, || {}).unwrap();
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", &viewer) };
        let mut a = app();
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        a.docs.prefs.live_preview = true;
        let t0 = Instant::now();
        let canonical = canonical_or_absolute(&path);
        (a.docs.links).link(id, canonical.into(), Some(1), None, t0);
        a.docs.links.start(a.docs.waker());
        let (mut edit, mut send, mut idle) = (vec![], vec![], vec![]);
        for k in 0..300u64 {
            let t = Instant::now();
            a.docs.edit(crate::docs::EditOp::Insert("x"), None);
            edit.push(t.elapsed());
            // 200 ms after the last pass: the rate limit has run out, the update is sent.
            let t = Instant::now();
            a.docs.link_poll(t0 + Duration::from_millis(200 * (k + 1)));
            send.push(t.elapsed());
            // Straight after: the same text again, nothing to send.
            let t = Instant::now();
            a.docs
                .link_poll(t0 + Duration::from_millis(200 * (k + 1) + 1));
            idle.push(t.elapsed());
        }
        let us = |v: &mut Vec<Duration>| {
            v.sort();
            (
                v[v.len() / 2].as_secs_f64() * 1e6,
                v[v.len() * 95 / 100].as_secs_f64() * 1e6,
                v[v.len() - 1].as_secs_f64() * 1e6,
            )
        };
        let len = a.docs.active_ready().unwrap().buffer.len_bytes();
        let (e, s, n) = (us(&mut edit), us(&mut send), us(&mut idle));
        eprintln!(
            "live preview, {len} bytes, 300 edits: edit alone p50 {:.1} us; link_poll with a send p50 {:.1} us, p95 {:.1} us, max {:.1} us; link_poll with nothing due p50 {:.2} us",
            e.0, s.0, s.1, s.2, n.0
        );
        // The sends were real: the viewer's stand-in got updates with the whole text (the courier
        // keeps only the newest of those that pile up, so fewer than 300 arrive).
        let mut got = (0, 0);
        while let Ok(r) = rx.recv_timeout(Duration::from_millis(500)) {
            got = (got.0 + 1, got.1.max(r.text.as_ref().map_or(0, |t| t.len())));
        }
        eprintln!(
            "the viewer's stand-in received {} updates, the longest text {} bytes",
            got.0, got.1
        );
        assert!(got.0 > 0 && got.1 >= len);
        a.docs.links.finish();
    }

    #[test]
    fn the_caret_in_a_long_line_tells_the_viewer_how_far_along_it_is() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-column");
        let rx = viewer(&dir);
        let got = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let quiet = || rx.recv_timeout(Duration::from_millis(300)).is_err();
        // Line 3 is one paragraph written as a single line, with letters of two bytes in it.
        let long = "d\u{fc}\u{15f}\u{fc}nce ".repeat(200);
        let path = dir.join("long.md");
        std::fs::write(&path, format!("# Title\n\n{long}\n\nend\n")).unwrap();
        let mut a = app();
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        let t0 = Instant::now();
        let later = |ms: u64| t0 + Duration::from_millis(ms);
        let canonical = canonical_or_absolute(&path);
        (a.docs.links).link(id, canonical.clone().into(), Some(1), None, t0);
        a.docs.links.start(a.docs.waker());
        // Onto the long line, far along it: the line and the caret's byte in it, from 1.
        a.docs.go_to(3, 1101);
        a.docs.link_poll(later(500));
        let r = got();
        assert!(r.follow && r.text.is_none() && r.path == canonical);
        assert_eq!((r.line, r.column), (Some(3), Some(1101)));
        // A few letters on nothing is sent; a stretch further on, the new place.
        a.docs.go_to(3, 1111);
        a.docs.link_poll(later(1000));
        assert!(quiet());
        a.docs.go_to(3, 1101 + 2 * link::COLUMN_STEP as usize);
        a.docs.link_poll(later(1500));
        assert_eq!(got().column, Some(1101 + 2 * link::COLUMN_STEP));
        // Typing there sends the text with the place the caret is left at.
        a.docs.prefs.live_preview = true;
        a.docs.edit(crate::docs::EditOp::Insert("xy"), None);
        a.docs.link_poll(later(2000));
        let r = got();
        assert!(r.text.is_some_and(|t| t.contains("xy")));
        assert_eq!(r.column, Some(1101 + 2 * link::COLUMN_STEP + 2));
        // What the viewer asks for ("Edit in mdedit" from a row inside the paragraph) puts
        // the caret at that byte of the line.
        a.handed_over(vec![Request {
            line: Some(3),
            column: Some(13),
            from: Some("mdview".into()),
            ..Request::new(&path)
        }]);
        let r = a.docs.active_ready().unwrap();
        assert_eq!(r.view.sel.caret - r.buffer.line_range(2).start, 12);
        a.docs.links.unlink(id);
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A viewer of before documents without a file: it answers `ok` to whatever it is sent and
    /// does nothing. Like every build before the authenticated hand-over (mdview 1.2.0 and
    /// older), it records its port as decimal text in `instance.port` beside its settings, so
    /// it is never sent a request and reads as older. The toolkit trusts such a file only in a
    /// folder no other account can write to, as a settings folder in the user's profile is; a
    /// temporary folder may let others in, so on Windows this one is made the user's alone. The
    /// guard keeps what makes it count as running.
    fn old_viewer(
        dir: &Path,
    ) -> (
        std::fs::File,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        use std::io::{BufRead, BufReader, Write};
        let settings = dir.join("old").join("viewer.ini");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        #[cfg(windows)]
        {
            let user = format!(
                "{}\\{}:(OI)(CI)F",
                std::env::var("USERDOMAIN").unwrap(),
                std::env::var("USERNAME").unwrap()
            );
            let made_private = std::process::Command::new("icacls")
                .arg(settings.parent().unwrap())
                .args(["/inheritance:r", "/grant:r", &user])
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(
                made_private.success(),
                "icacls could not make the folder private"
            );
        }
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::fs::write(settings.with_file_name("instance.port"), port.to_string()).unwrap();
        let mut lock = std::fs::OpenOptions::new();
        lock.write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            lock.share_mode(0);
        }
        let lock = lock.open(settings.with_file_name("instance.lock")).unwrap();
        // How many messages it was sent: a bare connection, to see whether it runs, sends none.
        let sent = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = sent.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let lines = BufReader::new(&stream).lines().map_while(Result::ok);
                if lines.take_while(|l| !l.is_empty()).count() > 0 {
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
                _ = (&stream).write_all(b"ok\n");
            }
        });
        // SAFETY: as in `viewer`.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", &settings) };
        (lock, sent)
    }

    #[test]
    fn a_viewer_too_old_for_a_document_without_a_file_is_said_so() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-older");
        let _running = old_viewer(&dir);
        let mut a = app();
        let u = a.docs.new_untitled();
        let id = a.docs.tabs[u].id;
        a.docs.edit(crate::docs::EditOp::Insert("# Notes\n"), None);
        let now = Instant::now();
        (a.docs.links).link_untitled(id, "Untitled 1".into(), link::Opening::default(), now);
        a.docs.links.start(a.docs.waker());
        a.docs.link_poll(now);
        // The courier learns it from the answer and wakes the window, which ends the link.
        let end = Instant::now() + Duration::from_secs(5);
        while !a.docs.links.is_empty() && Instant::now() < end {
            a.woken(Wake::Link);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(a.docs.links.is_empty());
        assert_eq!(
            a.docs.toast(Instant::now()),
            Some(strings::PREVIEW_VIEWER_OLDER)
        );
        assert!(
            !crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A viewer from before the authenticated hand-over (mdview 1.2.0) is sent nothing, not even
    /// a saved file, and the window says to update it rather than to save.
    #[test]
    fn a_viewer_from_before_the_authenticated_hand_over_is_sent_nothing() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-pre-auth");
        let (_lock, sent) = old_viewer(&dir);
        let path = dir.join("saved.md");
        std::fs::write(&path, "# Saved\n\none\n\ntwo\n\nthree\n").unwrap();
        let mut a = app();
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        let t0 = Instant::now();
        (a.docs.links).link(id, canonical_or_absolute(&path).into(), Some(1), None, t0);
        a.docs.links.start(a.docs.waker());
        // The viewer opened the file from its own launch; the caret moving is the first update
        // the link sends.
        a.docs.go_to(7, 1);
        a.docs.link_poll(t0 + Duration::from_millis(500));
        let end = Instant::now() + Duration::from_secs(5);
        while a.docs.toast(Instant::now()).is_none() && Instant::now() < end {
            a.woken(Wake::Link);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            a.docs.toast(Instant::now()),
            Some(strings::PREVIEW_VIEWER_OLDER)
        );
        assert_eq!(sent.load(std::sync::atomic::Ordering::SeqCst), 0);
        // Saving would not help: such a viewer is sent nothing at all.
        assert!(!strings::PREVIEW_VIEWER_OLDER.contains("save"));
        // The file's link stays, as for any older viewer (`link`'s
        // `a_viewer_too_old_for_such_a_document_ends_its_link_and_keeps_the_files`).
        a.docs.links.unlink(id);
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn preview_of_a_document_without_a_file_starts_the_viewer_bare() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-bare");
        let (script, record) = stand_in(&dir);
        // SAFETY: as in `viewer`.
        unsafe {
            std::env::set_var("MD_SISTER_MDVIEW", &script);
            std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", dir.join("none.ini"));
        }
        let mut a = app();
        let u = a.docs.new_untitled();
        let id = a.docs.tabs[u].id;
        a.docs.edit(crate::docs::EditOp::Insert("# Notes\n"), None);
        // No path, no line: the viewer is only started (or raised); the text goes by the link.
        a.command(C::PreviewInViewer);
        assert_eq!(recorded(&record, 2), ["--from", "mdedit"]);
        assert!(a.docs.links.contains(id));
        assert_eq!(a.docs.toast(Instant::now()), None);
        // The same command again stops the link and starts nothing.
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.is_empty());
        // Side by side with no window to measure: started all the same, with the hint.
        a.command(C::PreviewSideBySide);
        assert_eq!(recorded(&record, 4).len(), 4);
        assert!(a.docs.links.contains(id));
        assert_eq!(a.docs.toast(Instant::now()), Some(strings::PREVIEW_TILING));
        a.docs.links.unlink(id);
        // Over the cap there is nothing the viewer could be sent: said, and not linked.
        a.docs.edit(
            crate::docs::EditOp::Insert(&"word\n".repeat(sister::MAX_TEXT / 5 + 10)),
            None,
        );
        a.command(C::PreviewInViewer);
        assert!(a.docs.links.is_empty());
        assert_eq!(
            a.docs.toast(Instant::now()),
            Some(strings::PREVIEW_UNSAVED_TOO_LARGE)
        );
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(recorded(&record, 4).len(), 4);
        // SAFETY: as in `viewer`.
        unsafe {
            std::env::remove_var("MD_SISTER_MDVIEW");
            std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the viewer sends, as this window's listener reads it.
    fn arrived(request: &Request) -> Vec<Request> {
        let message = request.encode("mdedit");
        Request::parse(message.lines().skip(1).take_while(|l| !l.is_empty()))
    }

    #[test]
    fn the_viewer_closing_its_tab_ends_that_preview_and_opens_nothing() {
        let dir = scratch("hand-closed");
        let (one, two) = (file(&dir, "a.md"), file(&dir, "b.md"));
        let mut a = app();
        let i = open_now(&mut a, &one);
        let j = open_now(&mut a, &two);
        let (id, jd) = (a.docs.tabs[i].id, a.docs.tabs[j].id);
        let now = Instant::now();
        for k in [i, j] {
            let (kd, path) = (a.docs.tabs[k].id, a.docs.tabs[k].path.clone().unwrap());
            a.docs.links.link(kd, path.into(), Some(1), None, now);
        }
        let untitled = 999;
        (a.docs.links).link_untitled(untitled, "Untitled 9".into(), Default::default(), now);
        let tabs = a.docs.tabs.len();
        // The viewer's tab of b.md closed; it names the file as it was given it.
        a.handed_over(arrived(&Request {
            closed: true,
            from: Some("mdview".into()),
            ..Request::new(&two)
        }));
        assert!(a.docs.links.contains(id) && !a.docs.links.contains(jd));
        assert!(a.docs.links.contains(untitled));
        assert_eq!(a.docs.tabs.len(), tabs, "nothing was opened or closed");
        assert_eq!(a.docs.active(), Some(j), "nothing was switched to");
        // Its tab of a document without a file, by that document's name.
        a.handed_over(arrived(&Request {
            closed: true,
            from: Some("mdview".into()),
            ..Request::document(link::doc_name(untitled), "Untitled 9")
        }));
        assert!(a.docs.links.contains(id) && !a.docs.links.contains(untitled));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_viewer_closing_its_tab_relists_or_closes_an_open_menu() {
        let dir = scratch("hand-closed-menu");
        let (md, txt) = (file(&dir, "a.md"), file(&dir, "b.txt"));
        let mut a = app();
        a.docs.viewer = true;
        let closed = |path: &Path| {
            arrived(&Request {
                closed: true,
                from: Some("mdview".into()),
                ..Request::new(path)
            })
        };
        // Whether the Preview button's menu offers to stop the preview in mdview.
        let preview = |a: &App| {
            let popup = a.ui.popup.as_ref().expect("the menu stays open");
            let items = popup.root().items.iter();
            let mut rows = items.filter(|it| it.id == Act::Cmd(C::PreviewInViewer));
            rows.next().map(|it| it.label.starts_with("&Stop"))
        };
        // A Markdown file: the menu stays open, its rows as they were, "Stop" gone.
        let i = open_now(&mut a, &md);
        let id = a.docs.tabs[i].id;
        let path = a.docs.tabs[i].path.clone().unwrap();
        a.docs
            .links
            .link(id, path.into(), Some(1), None, Instant::now());
        a.open_popup(PopupKind::Preview);
        assert_eq!(preview(&a), Some(true));
        let rows = a.ui.popup.as_ref().unwrap().root().items.len();
        a.handed_over(closed(&md));
        assert!(!a.docs.links.contains(id));
        assert_eq!(preview(&a), Some(false));
        assert_eq!(a.ui.popup.as_ref().unwrap().root().items.len(), rows);
        // A file that is not Markdown lists the preview only while it runs: its rows would be
        // fewer, so the menu is closed rather than left with rows for items that are gone.
        a.ui.popup = None;
        let j = open_now(&mut a, &txt);
        let jd = a.docs.tabs[j].id;
        let path = a.docs.tabs[j].path.clone().unwrap();
        a.docs
            .links
            .link(jd, path.into(), Some(1), None, Instant::now());
        a.open_popup(PopupKind::Preview);
        assert_eq!(preview(&a), Some(true));
        let last = a.ui.popup.as_ref().unwrap().root().items.len() - 1;
        a.ui.popup.as_mut().unwrap().root_mut().hover = Some(last);
        a.handed_over(closed(&txt));
        assert!(!a.docs.links.contains(jd));
        assert!(a.ui.popup.is_none(), "closed, not left with stale rows");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_viewer_closed_while_nothing_was_sent_is_found_out_on_focus_and_in_a_menu() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-gone");
        let path = file(&dir, "a.md");
        let _viewer = viewer(&dir);
        let mut a = app();
        a.docs.viewer = true;
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        let file = a.docs.tabs[i].path.clone().unwrap();
        // Linked long enough ago that the viewer is past starting.
        let started = Instant::now().checked_sub(link::GRACE).unwrap();
        let (probed, probe) = std::sync::mpsc::channel();
        let link = |a: &mut App| {
            a.docs
                .links
                .link(id, file.clone().into(), Some(1), None, started);
            let probed = probed.clone();
            a.docs.links.start_with_test_probe(a.docs.waker(), move || {
                let alive = sister::alive(link::VIEWER);
                let _ = probed.send(alive);
                alive
            });
        };
        let settle = |a: &mut App| {
            let end = Instant::now() + Duration::from_secs(5);
            while !a.docs.links.is_empty() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
                a.woken(Wake::Link);
            }
        };
        link(&mut a);
        // The viewer runs: the window gaining focus asks, and the preview goes on.
        a.focus_gained();
        assert!(probe.recv_timeout(Duration::from_secs(5)).unwrap());
        a.woken(Wake::Link);
        assert!(a.docs.links.contains(id));
        // The viewer is closed, and nothing is sent to it: the next focus finds it gone.
        // (The port is recorded beside the settings file: another folder has none.)
        let gone = dir.join("gone").join("viewer.ini");
        // SAFETY: as in `viewer`.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", gone) };
        a.focus_gained();
        settle(&mut a);
        assert!(a.docs.links.is_empty());
        assert!(
            !crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // Opening the Preview button's menu asks too, and the open menu no longer offers to stop.
        link(&mut a);
        a.open_popup(PopupKind::Preview);
        let checked = |a: &App| {
            let popup = a.ui.popup.as_ref().expect("the menu stays open");
            let items = popup.root().items.iter();
            items
                .filter(|it| it.id == Act::Cmd(C::PreviewInViewer))
                .any(|it| it.label.starts_with("&Stop"))
        };
        assert!(checked(&a), "opened while the link was still there");
        settle(&mut a);
        assert!(a.docs.links.is_empty());
        assert!(!checked(&a));
        // A tab's menu too: it says "Stop the preview" while one runs.
        link(&mut a);
        a.ui.popup = None;
        a.compose();
        let tab = a.hit_rect(Hit::Tab(i)).expect("the tab is on screen");
        a.ui.mouse = (tab.cx(), tab.cy());
        a.right_press();
        let tab_checked = |a: &App| {
            let popup = a.ui.popup.as_ref().expect("the tab menu stays open");
            assert_eq!(popup.kind, PopupKind::Tab(i));
            let items = popup.root().items.iter();
            items
                .filter(|it| it.id == Act::TabCmd(C::PreviewInViewer, i))
                .any(|it| it.label.starts_with("Sto&p"))
        };
        assert!(tab_checked(&a));
        settle(&mut a);
        assert!(a.docs.links.is_empty());
        assert!(!tab_checked(&a));
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A key or a click is what asks when the focus never changed (the window had it already,
    /// or the viewer was closed while a link was still in its grace and the focus check came
    /// then): the click goes through the window's own event path, and the link ends.
    #[test]
    fn a_click_with_a_link_past_its_grace_finds_a_closed_viewer() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-click-gone");
        let path = file(&dir, "a.md");
        let _viewer = viewer(&dir);
        let mut a = app();
        a.docs.viewer = true;
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        let file = a.docs.tabs[i].path.clone().unwrap();
        let started = Instant::now().checked_sub(link::GRACE).unwrap();
        a.docs.links.link(id, file.into(), Some(1), None, started);
        a.docs.links.start(a.docs.waker());
        // The viewer is closed, and the window already had the focus: nothing has asked.
        let gone = dir.join("gone").join("viewer.ini");
        // SAFETY: as in `viewer`.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", gone) };
        a.on_window_event(WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            device_id: DeviceId::dummy(),
        });
        let end = Instant::now() + Duration::from_secs(5);
        while !a.docs.links.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
            a.woken(Wake::Link);
        }
        assert!(
            a.docs.links.is_empty(),
            "the click asked, and the viewer was gone"
        );
        assert!(
            !crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A key's press asks after the viewer, as a click does; its release and its auto-repeat
    /// do not, so holding or letting go of a key is not a probe. The key's two booleans are the
    /// ones the window's event path passes (`ask_on_key`, from `KeyboardInput`, which a test
    /// cannot build: winit keeps one of its fields private).
    #[test]
    fn a_key_press_asks_but_its_release_and_auto_repeat_do_not() {
        let _one = SISTER_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = scratch("hand-key-gone");
        let path = file(&dir, "a.md");
        let _viewer = viewer(&dir);
        let mut a = app();
        a.docs.viewer = true;
        let i = open_now(&mut a, &path);
        let id = a.docs.tabs[i].id;
        let file = a.docs.tabs[i].path.clone().unwrap();
        let started = Instant::now().checked_sub(link::GRACE).unwrap();
        a.docs.links.link(id, file.into(), Some(1), None, started);
        a.docs.links.start(a.docs.waker());
        // The viewer is closed, and nothing has asked: an ask now would end the link.
        let gone = dir.join("gone").join("viewer.ini");
        // SAFETY: as in `viewer`.
        unsafe { std::env::set_var("MD_SISTER_MDVIEW_SETTINGS", gone) };
        let pump = |a: &mut App, for_ms: u64| {
            let end = Instant::now() + Duration::from_millis(for_ms);
            while Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
                a.woken(Wake::Link);
            }
        };
        a.ask_on_key(ElementState::Released, false);
        pump(&mut a, 300);
        assert!(
            !a.docs.links.is_empty(),
            "a key's release asks nothing, so the closed viewer is not found"
        );
        a.ask_on_key(ElementState::Pressed, true);
        a.woken(Wake::Link);
        pump(&mut a, 300);
        assert!(
            !a.docs.links.is_empty(),
            "a key's auto-repeat asks nothing either"
        );
        // The press does, and the link ends as for a click.
        a.ask_on_key(ElementState::Pressed, false);
        let end = Instant::now() + Duration::from_secs(5);
        while !a.docs.links.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
            a.woken(Wake::Link);
        }
        assert!(
            a.docs.links.is_empty(),
            "the press asked, and the viewer was gone"
        );
        assert!(
            !crate::status::fields(&a.docs)
                .1
                .contains(&"Previewing".to_string())
        );
        // SAFETY: as in `viewer`.
        unsafe { std::env::remove_var("MD_SISTER_MDVIEW_SETTINGS") };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
