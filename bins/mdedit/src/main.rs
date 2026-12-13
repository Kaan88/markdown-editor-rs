//! mdedit: winit for the window and input, softbuffer for the pixels, every control drawn by this
//! crate or by mdshared-ui. Phase 1 is read-only.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// `eprintln!` for this crate, shadowing `std`'s in every module below: a stderr that is gone (a
/// closed pipe) is ignored instead of being a panic, which the release build (`panic = "abort"`)
/// would turn into the end of the program. `tests/closed_stderr.rs` holds it.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

mod ai;
mod ai_ui;
mod app;
mod args;
mod chrome;
mod commands;
mod compare;
mod docs;
mod format_bar;
mod frost;
mod hunks_ui;
mod image_paste;
mod import_draw;
mod import_ui;
mod keys;
mod languages;
mod library_pane;
mod link;
mod live;
mod macros;
mod marks;
mod minimap;
mod motion;
mod move_carry;
mod move_draw;
mod move_ui;
mod note_draw;
mod note_ui;
mod notes_plan_draw;
mod notes_plan_ui;
mod notes_task;
mod outline;
mod overlays;
mod palette;
mod panes;
mod parts_draw;
mod parts_ui;
mod picture_view;
mod places;
mod plan_demo;
mod plan_ui;
mod platform;
mod preview_pane;
#[path = "../../process_tree.rs"]
mod process_tree;
mod recall;
mod recovery;
mod recycle;
mod replace_ui;
mod results;
mod run_standing;
mod sent_card;
mod sent_card_draw;
mod session;
mod settings_entrance;
mod status;
mod task_draw;
mod task_ui;
mod trace;
mod ui;
mod updater;
mod view;
mod viewer_exit;

fn main() {
    // A release build reads `MDV_ENGINE` and `MDEDIT_UPDATE_MANIFEST` only after the program says so
    // (toolkit addac76), and this is before anything can start a preview pane or look for an update.
    // The embedded pane's renderer reads `MDV_ENGINE` in this process; the build without it starts
    // `mdview --preview-server` with the variable set, and mdview allows it in its own process.
    // `MDEDIT_UPDATE_MANIFEST` stays honoured in release (docs/CODE.md, tests/mac-update.sh;
    // docs/DECISIONS.md, 2026-11-30).
    #[cfg(feature = "embedded-preview")]
    mdview_render::allow_engine_env();
    mdshared_app::updater::allow_manifest_env();
    // First of what follows: a crash from here on leaves a report for the next start.
    if let Some(dir) = app::crash_dir_of_this_launch() {
        mdshared_app::crash::install("mdedit", env!("CARGO_PKG_VERSION"), dir);
    }
    std::process::exit(app::run());
}
