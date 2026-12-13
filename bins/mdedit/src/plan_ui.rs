//! The plan screen (`docs/ai-library-plan.md` 5.3). The card, its state, its events and its
//! drawing live in the shared crates (`mdshared_ui::plan`, D-081) and are kept here by their old
//! names, so `crate::plan_ui` reads as before. What is mdedit's is where the headings come from:
//! the function list, which the shared card does not depend on. The window's wiring is
//! `app/plan.rs`, the writer `app/plan_write.rs`.
//!
//! Nothing here exists until a plan is opened, so it is nothing on the launch path.

use mdedit_core::buffer::Buffer;
use mdedit_core::split::Heading;

pub use mdshared_ui::plan::*;

/// A split's preview probes the same bounded, regular-file input as its writer.
pub fn split_reader() -> Reader {
    Box::new(
        |path| match crate::library_pane::read_regular_own_path(path, 8 * 1024 * 1024) {
            Ok(bytes) => Some(Found {
                len: bytes.len() as u64,
                hash: fingerprint(&bytes),
            }),
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && path
                        .symlink_metadata()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                None
            }
            Err(_) => Some(Found {
                len: u64::MAX,
                hash: 0,
            }),
        },
    )
}

/// Same-byte files at a new group's destination still need their first listings. The shared
/// plan defaults to leaving these unticked even if the group file was deleted.
pub fn relink_new_group(screen: &mut PlanScreen) {
    if !screen.dest.is_new || !screen.targets.iter().any(|target| target.already) {
        return;
    }
    let edited = screen.edited;
    for (i, _) in screen.targets.iter().enumerate().filter(|(_, t)| t.already) {
        screen.plan.set_ticked(i, true);
    }
    screen.set_dest(screen.dest.clone());
    screen.edited = edited;
    relink_notice(screen);
}

/// Keep the shared same-file notice accurate when an existing file is ticked for linking.
pub fn relink_notice(screen: &mut PlanScreen) {
    if !screen
        .targets
        .iter()
        .enumerate()
        .any(|(i, t)| t.already && screen.ticked(i))
    {
        return;
    }
    if let Some(notice) = &mut screen.notice
        && let Some(text) = notice.text.strip_suffix(" They are unticked.")
    {
        notice.text = format!("{text} Ticked notes will be listed without rewriting them.");
    }
}

/// The most headings read from a document.
const HEADINGS_MAX: usize = 200_000;

/// The headings of a document as the function list finds them (it skips fences and front
/// matter): a line and a level, for `split::plan`.
pub fn headings_of(doc: &Buffer) -> Vec<Heading> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (symbols, _) = mdedit_outline::symbols(
        doc.rope(),
        mdedit_outline::Flavor::Markdown,
        HEADINGS_MAX,
        &cancel,
    );
    symbols
        .iter()
        .filter(|s| s.kind == mdedit_outline::Kind::Heading)
        .map(|s| Heading {
            line: s.line,
            level: s.depth.saturating_add(1),
        })
        .collect()
}
