use super::*;
use crate::ai::PictureInfo;

fn ready(bytes: u64, w: u32, ow: u32) -> Measure {
    Measure::Ready(PictureInfo {
        format: "jpeg".into(),
        width: w,
        height: w / 2,
        bytes,
        sha256: "s".into(),
        original_width: ow,
        original_height: ow / 2,
        done: Vec::new(),
        thumb: None,
    })
}

/// Pictures plan 13: the footer says what goes, in bytes and requests, the button names what
/// leaves, and nothing is said to be sent with the AI off.
#[test]
fn the_footer_and_the_button_say_what_leaves() {
    let a = ready(1_000_000, 1568, 4000);
    let b = ready(500_000, 800, 800);
    assert_eq!(
        summary(&[&a, &b], 1, HowMany::AsNeeded, true),
        "2 pictures, 1.5 MB as sent, and 1 text file \u{00B7} 2 requests"
    );
    assert_eq!(
        summary(&[&a, &Measure::Waiting], 0, HowMany::AsNeeded, true),
        "2 pictures, measuring \u{00B7} 2 requests"
    );
    assert_eq!(
        summary(&[&Measure::Waiting], 0, HowMany::One, false),
        "1 picture \u{00B7} no request"
    );
    assert_eq!(primary_label(5, 1, true), "Send 5 pictures and 1 file");
    assert_eq!(primary_label(0, 2, true), "Send 2 files");
    assert_eq!(primary_label(5, 1, false), "Make the notes");
}

/// Pictures plan 3 and 11: a look per four pictures, and the arrange unless it is one note per
/// picture.
#[test]
fn a_run_makes_a_look_per_four_pictures_and_one_arrange() {
    assert_eq!(requests(5, 1, HowMany::AsNeeded), 3);
    assert_eq!(requests(8, 0, HowMany::One), 3);
    assert_eq!(requests(5, 0, HowMany::PerPicture), 2);
    assert_eq!(requests(0, 2, HowMany::PerPicture), 1);
    let b = batches(&[0, 1, 2, 3, 4, 7]);
    assert_eq!(b, vec![vec![0, 1, 2, 3], vec![4, 7]]);
}

/// Pictures plan 11: a limit hit is said with both numbers.
#[test]
fn a_limit_is_said_with_both_numbers() {
    assert_eq!(
        blocked(104, 0, false).as_deref(),
        Some("104 pictures are ticked: a run takes 100.")
    );
    assert_eq!(
        blocked(3, 250_001, false).as_deref(),
        Some("The text files are 251 KB together: a run takes 200 KB.")
    );
    assert!(blocked(100, 200_000, false).is_none());
    assert!(blocked(1, 0, true).is_some(), "it waits for the measures");
}

/// Pictures plan 12: the names of the copies mean nothing when nothing is copied, and adding to
/// notes already there is not in this build.
#[test]
fn the_options_ticks_follow_each_other() {
    let o = NotesOptions::default();
    assert!(Tick::Rename.enabled(&o));
    let off = Tick::Copy.toggled(o);
    assert!(!off.copy && !Tick::Rename.enabled(&off));
    assert!(!Tick::AddToNotes.enabled(&o));
    assert_eq!(Tick::AddToNotes.toggled(o), o);
    assert_eq!(long_side(&o), 1568);
    assert_eq!(long_side(&Tick::Larger.toggled(o)), 2576);
}

/// Pictures plan 15: "Try it again" sends the failed looks and keeps the answered ones; "Go on
/// with N" leaves the failed ones out.
#[test]
fn a_failed_look_is_sent_again_or_left_out_and_the_answers_stay() {
    let mut r = Run {
        batches: vec![vec![0, 1, 2, 3], vec![4, 5]],
        next: 2,
        answered: vec![0],
        failed: vec![(1, "Too many requests.".into())],
        stopped: true,
        ..Run::default()
    };
    assert!(r.failed_at(4) && !r.failed_at(0));
    assert_eq!(r.looked(), 4);
    let mut again = r.clone();
    again.again();
    assert_eq!(again.batches, vec![vec![0, 1, 2, 3], vec![4, 5]]);
    assert_eq!((again.next, again.answered.clone()), (1, vec![0]));
    assert!(!again.stopped && again.failed.is_empty());
    r.go_on();
    assert_eq!(r.batches, vec![vec![0, 1, 2, 3]]);
    assert!(r.looks_ended() && r.failed.is_empty());
    assert_eq!(r.looked(), 4);
}

/// Fable's review of V3, 2 and 3: a failure stops the batches not yet sent; "Try it again"
/// sends them after the failed one, and "Go on with N" sends them without it. Neither counts
/// them as looked at.
#[test]
fn the_batches_never_sent_still_go_after_a_failure() {
    let r = Run {
        batches: vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6]],
        next: 2,
        answered: vec![1],
        failed: vec![(0, "Lost.".into())],
        stopped: true,
        ..Run::default()
    };
    assert_eq!(r.going_on_with(), 5);
    let mut again = r.clone();
    again.again();
    assert_eq!(
        again.batches,
        vec![vec![2, 3], vec![0, 1], vec![4, 5], vec![6]]
    );
    assert_eq!((again.next, again.answered.clone()), (1, vec![0]));
    assert_eq!(again.looked(), 2);
    let mut on = r;
    on.go_on();
    assert_eq!(on.batches, vec![vec![2, 3], vec![4, 5], vec![6]]);
    assert_eq!((on.next, on.answered.clone()), (1, vec![0]));
    assert!(on.looking(), "the rest still go");
    assert_eq!(on.looked(), 2);
}

/// Fable's review of V3, 5: looks are kept for the same instruction, and for the text written
/// out only when they were asked for it.
#[test]
fn looks_are_kept_only_for_what_they_were_asked() {
    let r = Run {
        instruction: "Rooms".into(),
        text_out: false,
        ..Run::default()
    };
    assert!(r.keeps("Rooms", false));
    assert!(!r.keeps("Rooms", true));
    assert!(!r.keeps("Shops", false));
    let t = Run {
        text_out: true,
        ..r
    };
    assert!(t.keeps("Rooms", false));
}

/// Fable's review of V3, 7: a pasted picture left by a window that never closed goes after a
/// day; a younger one, and any other file, stays.
#[test]
fn only_old_pasted_pictures_are_swept() {
    let dir = std::env::temp_dir().join(format!("mdedit-sweep-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let old = dir.join("Screenshot 1.png");
    let young = dir.join("Screenshot 2.png");
    let other = dir.join("mine.png");
    for p in [&old, &young, &other] {
        std::fs::write(p, b"x").expect("file");
    }
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600);
    for p in [&old, &other] {
        std::fs::File::options()
            .write(true)
            .open(p)
            .and_then(|f| f.set_modified(then))
            .expect("time");
    }
    let swept = stale_pasted(&dir, std::time::SystemTime::now());
    assert_eq!(swept, vec![old]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A thumbnail is kept small (pictures plan 6: the editor's memory does not grow with a photo),
/// and a transparent pixel adds no colour to its neighbour.
#[test]
fn a_thumbnail_is_kept_small_and_its_cutout_has_no_fringe() {
    let (w, h) = (160u32, 80u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (k, px) in rgba.chunks_mut(4).enumerate() {
        if k % 2 == 0 {
            px.copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let (out, nw, nh) = small(&rgba, w, h, 80);
    assert_eq!((nw, nh), (80, 40));
    assert_eq!(out.len(), (80 * 40 * 4) as usize);
    assert_eq!(
        &out[..4],
        &[255, 0, 0, 127],
        "red, half covered: no black in it"
    );
    let (same, sw, sh) = small(&rgba[..(40 * 20 * 4)], 40, 20, 80);
    assert_eq!((sw, sh, same.len()), (40, 20, 40 * 20 * 4));
    assert_eq!(
        small(&[1, 2], 4, 4, 80).1,
        0,
        "a short buffer is no picture"
    );
}

/// A picture's row says what goes from the engine's figures: smaller, or as it is.
#[test]
fn a_row_says_what_the_picture_is_sent_as() {
    assert_eq!(sent_as(&Measure::Waiting), "measuring\u{2026}");
    assert_eq!(
        sent_as(&ready(204_000, 1568, 4000)),
        "sent smaller: 1568 \u{00D7} 784 \u{00B7} 204 KB"
    );
    assert_eq!(sent_as(&ready(204_000, 800, 800)), "sent as it is");
}

/// Fable's review of V3, 6: Ctrl+V takes the clipboard's text when there is some, and a
/// picture only on Write notes.
#[test]
fn a_paste_takes_the_text_before_the_picture() {
    use crate::task_ui::TaskKind;
    assert!(paste_is_a_picture(TaskKind::Notes, None));
    assert!(paste_is_a_picture(TaskKind::Notes, Some("  ")));
    assert!(!paste_is_a_picture(TaskKind::Notes, Some("A1\tB1")));
    assert!(!paste_is_a_picture(TaskKind::Rewrite, None));
}

/// Fable's review of V3 round 2, 1: a batch left with no picture is never sent again.
#[test]
fn an_empty_batch_is_never_sent_again() {
    let mut r = Run {
        batches: vec![vec![], vec![0, 1]],
        next: 2,
        failed: vec![(1, "Lost.".into())],
        stopped: true,
        ..Run::default()
    };
    r.again();
    assert_eq!(r.batches, vec![vec![0, 1]]);
}

/// Audit S-02: a pasted picture's folder is the user's own: beside the settings file of the run,
/// else a per-process name in the temporary folder; never the fixed shared one.
#[test]
fn the_pasted_folder_is_beside_the_settings_file_or_per_process() {
    let settings = std::env::temp_dir()
        .join("scratch-s02")
        .join("settings.ini");
    assert_eq!(
        pasted_dir_in(settings.parent()),
        settings.parent().expect("parent").join("mdedit-pasted")
    );
    let last = pasted_dir_in(None);
    assert_eq!(last.parent(), Some(std::env::temp_dir().as_path()));
    let name = last
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(name, format!("mdedit-pasted-{}", std::process::id()));
}

/// Rule 9: a test build never uses the owner's data folder, whatever root was set.
#[test]
fn a_test_build_never_pastes_into_the_data_folder() {
    if let Some(data) = mdshared_app::settings::data_dir("mdedit") {
        set_pasted_root(Some(&data.join("settings.ini")));
        assert!(!pasted_dir().starts_with(&data), "{:?}", pasted_dir());
    }
}

/// A half-written temporary a crash left is swept after a day like a picture.
#[test]
fn a_stale_temporary_of_a_cut_write_is_swept() {
    let dir = std::env::temp_dir().join(format!("mdedit-s02-tmp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let tmp = dir.join("Screenshot 5.png.123.0.tmp");
    std::fs::write(&tmp, b"x").expect("file");
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600);
    std::fs::File::options()
        .write(true)
        .open(&tmp)
        .and_then(|f| f.set_modified(then))
        .expect("time");
    assert_eq!(stale_pasted(&dir, std::time::SystemTime::now()), vec![tmp]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file or a link where the folder should be is refused, not written through.
#[test]
fn a_file_in_place_of_the_pasted_folder_is_refused() {
    let base = std::env::temp_dir().join(format!("mdedit-s02-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("base");
    let dir = base.join("mdedit-pasted");
    std::fs::write(&dir, b"not a folder").expect("file");
    assert!(write_private(&dir, &dir.join("a.png"), b"x").is_err());
    let _ = std::fs::remove_dir_all(&base);
}

/// The folder is written whole, holds the bytes, and a file in it counts as pasted.
#[test]
fn a_private_write_keeps_the_bytes_and_the_file_is_pasted() {
    let dir = crate::notes_task::pasted_dir();
    let path = dir.join(format!("Screenshot s02-{}.png", std::process::id()));
    write_private(&dir, &path, b"png bytes").expect("write");
    assert_eq!(std::fs::read(&path).expect("read"), b"png bytes");
    assert!(is_pasted(&path));
    let _ = std::fs::remove_file(&path);
}

/// On Unix the folder is 0700 after a write, also one that was there with a looser mode.
#[cfg(unix)]
#[test]
fn the_pasted_folder_is_private_even_when_it_was_there_already() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("mdedit-s02-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).expect("loose");
    write_private(&dir, &dir.join("a.png"), b"x").expect("write");
    let mode = std::fs::metadata(&dir).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    let fresh = dir.join("fresh").join("nested");
    write_private(&fresh, &fresh.join("b.png"), b"x").expect("write");
    let mode = std::fs::metadata(&fresh)
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    let _ = std::fs::remove_dir_all(&dir);
}

/// On Unix a planted link in place of the folder is refused, and nothing is written through it.
#[cfg(unix)]
#[test]
fn a_link_in_place_of_the_pasted_folder_is_refused() {
    let base = std::env::temp_dir().join(format!("mdedit-s02-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let target = base.join("elsewhere");
    std::fs::create_dir_all(&target).expect("target");
    let dir = base.join("mdedit-pasted");
    std::os::unix::fs::symlink(&target, &dir).expect("link");
    assert!(write_private(&dir, &dir.join("a.png"), b"x").is_err());
    assert!(!target.join("a.png").exists());
    let _ = std::fs::remove_dir_all(&base);
}
