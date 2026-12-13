//! What "AI runs…" marks beforehand (`run_standing`), and that the mark says what Undo does,
//! standing by standing: signed, unsigned inside the library, unsigned outside it, an unsigned
//! move, and a signature that is not this account's.

use super::files_tests::scratch;
use super::library_write_tests::app_in;
use super::*;
use crate::run_standing::{Mark, of};
use mdedit_core::runs::{self, Record, RewriteFile};

struct NoGate;

impl runs::Gate for NoGate {
    fn add_links(&mut self, _: &Path, _: &[runs::Link]) -> Result<(), String> {
        Ok(())
    }
    fn remove_links(
        &mut self,
        _: &Path,
        _: &[runs::LinkRemoval],
        _: &[Vec<String>],
    ) -> Result<(), String> {
        Ok(())
    }
}

/// A finished rewrite of `notes.txt` in `folder`, from "one" to "ONE", signed by this process.
struct Made {
    dir: PathBuf,
    library: PathBuf,
    file: PathBuf,
    path: PathBuf,
    record: Record,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn made(tag: &str, inside_library: bool) -> Made {
    let dir = scratch(tag);
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let folder = if inside_library {
        library.join("Notes")
    } else {
        dir.join("elsewhere")
    };
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("notes.txt");
    std::fs::write(&file, "one\n").unwrap();
    let (path, mut record) = runs::start_rewrite(&library, "x", None, &file).expect("a record");
    let rewrite = RewriteFile {
        path: file.clone(),
        before: "one\n".into(),
        after: "ONE\n".into(),
        bom: false,
    };
    runs::rewrite_into(&path, &mut record, &library, &rewrite).expect("the write");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ONE\n");
    Made {
        dir,
        library,
        file,
        path,
        record,
    }
}

/// The record as an older mdedit left it: the same run, with no signature on it. Any change to
/// a record makes it another one to the toolkit, so nothing here is known to be genuine.
fn unsigned(m: &Made) -> Record {
    let mut record = m.record.clone();
    record.instruction = "an older run".into();
    assert_eq!(runs::standing(&record), runs::Standing::Unsigned);
    record
}

/// Why the toolkit's undo refuses `record`, as it says it, or `None`.
fn undo_refusal(m: &Made, record: &Record) -> Option<String> {
    // The toolkit executes against the record actually on disk. Write the older,
    // unsigned fixture as such, while leaving the signed and tampered fixtures alone.
    if runs::standing(record) == runs::Standing::Unsigned {
        std::fs::write(&m.path, record.to_json(&m.library)).unwrap();
    }
    let record = runs::load(&m.path, &m.library).expect("the record under test");
    let planned = runs::prepare(&record, &m.library).refusal;
    let done = runs::undo(&m.path, &record, &m.library, &mut NoGate).refusal;
    assert_eq!(planned, done, "the plan and the undo say the same");
    done
}

#[test]
fn a_signed_run_has_no_mark_and_undo_acts() {
    let m = made("standing-signed", true);
    assert_eq!(runs::standing(&m.record), runs::Standing::Signed);
    assert_eq!(of(&m.record, &m.library), None);
    assert_eq!(undo_refusal(&m, &m.record), None);
    assert_eq!(std::fs::read_to_string(&m.file).unwrap(), "one\n");
}

#[test]
fn an_unsigned_run_inside_the_library_is_marked_but_not_blocked_and_undo_acts() {
    let m = made("standing-inside", true);
    let record = unsigned(&m);
    let mark = of(&record, &m.library).expect("a mark");
    assert_eq!(mark, Mark::Unsigned);
    assert!(!mark.blocks());
    assert_eq!(undo_refusal(&m, &record), None);
    assert_eq!(std::fs::read_to_string(&m.file).unwrap(), "one\n");
}

#[test]
fn an_unsigned_run_reaching_outside_the_library_is_blocked_and_undo_refuses_it() {
    let m = made("standing-outside", false);
    let record = unsigned(&m);
    let mark = of(&record, &m.library).expect("a mark");
    assert_eq!(mark, Mark::UnsignedOutside(m.file.clone()));
    assert!(mark.blocks());
    let why = undo_refusal(&m, &record).expect("undo refuses");
    assert!(why.contains("outside the library folder"), "{why}");
    assert!(why.contains(&m.file.display().to_string()), "{why}");
    assert_eq!(std::fs::read_to_string(&m.file).unwrap(), "ONE\n");
}

#[test]
fn an_unsigned_move_needs_review_before_undo() {
    let m = made("standing-move", true);
    let mut record = unsigned(&m);
    record.kind = runs::Kind::Move;
    let mark = of(&record, &m.library).expect("a mark");
    assert_eq!(mark, Mark::UnsignedMove);
    assert!(mark.blocks());
    assert!(mark.text().contains("review the move"));
    let planned = mdedit_core::moves::prepare(&record, &m.library);
    assert_eq!(
        planned.refusal.as_deref(),
        Some(runs::UNSIGNED_MOVE),
        "the move's own undo refuses it for want of a signature"
    );
}

#[test]
fn a_record_whose_signature_is_not_this_accounts_is_refused_and_so_is_its_undo() {
    let m = made("standing-refused", true);
    let text = std::fs::read_to_string(&m.path).unwrap();
    assert!(text.contains("\"instruction\": \"x\""), "{text}");
    std::fs::write(
        &m.path,
        text.replacen("\"instruction\": \"x\"", "\"instruction\": \"y\"", 1),
    )
    .unwrap();
    let record = runs::load(&m.path, &m.library).expect("a record");
    assert_eq!(runs::standing(&record), runs::Standing::Refused);
    let mark = of(&record, &m.library).expect("a mark");
    assert_eq!(mark, Mark::Refused);
    assert!(mark.blocks());
    assert_eq!(
        undo_refusal(&m, &record).as_deref(),
        Some(runs::RECORD_NOT_CHECKED)
    );
    assert_eq!(std::fs::read_to_string(&m.file).unwrap(), "ONE\n");
}

#[test]
fn a_run_of_a_kind_with_library_files_is_blocked_when_one_leads_outside() {
    let m = made("standing-links", true);
    let mut record = unsigned(&m);
    record.kind = runs::Kind::Links;
    record.group.file = m.dir.join("elsewhere").join("Trips.md");
    let mark = of(&record, &m.library).expect("a mark");
    assert!(matches!(mark, Mark::UnsignedOutside(_)), "{mark:?}");
    assert!(undo_refusal(&m, &record).is_some(), "undo refuses it too");
    record.group.file = m.library.join("Trips.md");
    assert_eq!(of(&record, &m.library), Some(Mark::Unsigned));
}

#[test]
fn an_undone_run_carries_no_mark() {
    let m = made("standing-undone", false);
    let mut record = unsigned(&m);
    record.state = runs::State::Undone;
    assert_eq!(of(&record, &m.library), None);
}

#[test]
fn a_path_that_is_not_absolute_or_climbs_out_is_outside() {
    let m = made("standing-climb", true);
    let mut record = unsigned(&m);
    record.originals[0].path = m.library.join("Notes").join("..").join("..").join("x.txt");
    assert!(matches!(
        of(&record, &m.library),
        Some(Mark::UnsignedOutside(_))
    ));
    record.originals[0].path = PathBuf::from("notes.txt");
    assert!(matches!(
        of(&record, &m.library),
        Some(Mark::UnsignedOutside(_))
    ));
}

/// The list is marked when it opens, from the records on disk, and the undo question of a
/// marked run says what the mark says.
#[test]
fn the_list_marks_what_undo_refuses_and_the_question_agrees() {
    let dir = scratch("standing-list");
    let library = dir.join("library");
    std::fs::create_dir_all(&library).unwrap();
    let mut a = app_in(&dir);
    // Three records in the one library: a signed rewrite, one with its signature taken off and
    // its text changed (unsigned, outside), and one whose text changed under its signature.
    let make = |tag: &str, inside: bool| -> Made {
        let m = made(tag, inside);
        // Copied into this library's runs folder, read from there.
        let runs_dir = library.join(runs::RUNS_DIR);
        std::fs::create_dir_all(&runs_dir).unwrap();
        // The names are made from the second, so each copy gets its own.
        let to = runs_dir.join(format!(
            "{tag}-{}",
            m.path.file_name().unwrap().to_string_lossy()
        ));
        std::fs::copy(&m.path, &to).unwrap();
        Made {
            dir: m.dir.clone(),
            library: library.clone(),
            file: m.file.clone(),
            path: to,
            record: m.record.clone(),
        }
    };
    let signed = make("standing-list-signed", true);
    let outside = make("standing-list-outside", false);
    let changed = make("standing-list-changed", true);
    let text = std::fs::read_to_string(&outside.path).unwrap();
    let cut = text.find(",\n  \"signature\"").expect("signed");
    std::fs::write(
        &outside.path,
        format!("{}\n}}\n", &text[..cut]).replacen(
            "\"instruction\": \"x\"",
            "\"instruction\": \"older\"",
            1,
        ),
    )
    .unwrap();
    let text = std::fs::read_to_string(&changed.path).unwrap();
    assert!(text.contains("\"instruction\": \"x\""), "{text}");
    std::fs::write(
        &changed.path,
        text.replacen("\"instruction\": \"x\"", "\"instruction\": \"y\"", 1),
    )
    .unwrap();
    assert_ne!(signed.path, outside.path);
    assert_ne!(signed.path, changed.path);
    assert_ne!(outside.path, changed.path);

    a.open_runs();
    assert_eq!(a.ui.runs.list.len(), 3, "all three are listed");
    let mark_of = |a: &App, p: &Path| a.ui.runs.marks.get(p).cloned();
    assert_eq!(mark_of(&a, &signed.path), None);
    assert!(matches!(
        mark_of(&a, &outside.path),
        Some(Mark::UnsignedOutside(_))
    ));
    assert_eq!(mark_of(&a, &changed.path), Some(Mark::Refused));

    for (m, why) in [
        (&signed, None),
        (&outside, Some("outside the library folder")),
        (&changed, Some(runs::RECORD_NOT_CHECKED)),
    ] {
        a.run_undo_ask(m.path.clone());
        let (_, sentence, can) = a.ui.runs.undo.clone().expect("the question");
        match why {
            None => assert!(can, "a signed run is not refused: {sentence}"),
            Some(why) => {
                assert!(!can, "the question refuses too: {sentence}");
                assert!(sentence.contains(why), "{sentence}");
            }
        }
        assert_eq!(
            can,
            !mark_of(&a, &m.path).is_some_and(|k| k.blocks()),
            "the question and the mark agree"
        );
    }
}

/// `m`'s run as an older mdedit left it, writing `file` instead: the mark, and the toolkit's
/// own undo of the same record, which must say the same.
#[cfg(windows)]
fn mark_and_refusal(m: &Made, file: PathBuf) -> (Option<Mark>, Option<String>) {
    let mut record = unsigned(m);
    record.originals[0].path = file;
    (of(&record, &m.library), undo_refusal(m, &record))
}

/// Windows names are the same in any letter case: a file below the library spelled in other
/// case is inside it, and the toolkit's undo says the same.
#[cfg(windows)]
#[test]
fn a_path_that_differs_from_the_library_only_in_case_is_inside() {
    let m = made("standing-case", true);
    let shouted = PathBuf::from(m.file.to_string_lossy().to_uppercase());
    assert_ne!(shouted, m.file);
    let (mark, refusal) = mark_and_refusal(&m, shouted);
    assert_eq!(mark, Some(Mark::Unsigned));
    assert_eq!(refusal, None);
}

/// Another drive is outside, whether or not it is there: the comparison is of the paths.
#[cfg(windows)]
#[test]
fn a_path_on_another_drive_is_outside() {
    let m = made("standing-drive", true);
    let own = m.library.to_string_lossy().to_uppercase();
    let other = if own.starts_with("Z:") { "Y:" } else { "Z:" };
    let far = PathBuf::from(format!("{other}\\mdedit-no-such-drive\\notes.txt"));
    let (mark, refusal) = mark_and_refusal(&m, far.clone());
    assert_eq!(mark, Some(Mark::UnsignedOutside(far)));
    assert!(
        refusal
            .expect("undo refuses")
            .contains("outside the library folder")
    );
}

/// A directory junction inside the library that leads out of it: a run writing through it
/// reaches outside, and the toolkit's undo says so.
#[cfg(windows)]
#[test]
fn a_junction_inside_the_library_that_leads_outside_is_outside() {
    let m = made("standing-junction", true);
    let target = m.dir.join("elsewhere");
    std::fs::create_dir_all(&target).unwrap();
    let link = m.library.join("Door");
    let made_link = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(&link)
        .arg(&target)
        .output()
        .is_ok_and(|o| o.status.success());
    if !made_link {
        eprintln!("skipped: mklink /J failed here");
        return;
    }
    let through = link.join("notes.txt");
    std::fs::write(&through, "one\n").unwrap();
    let (mark, refusal) = mark_and_refusal(&m, through.clone());
    // Leave the junction before the folder is removed: remove_dir_all must not follow it.
    let _ = std::fs::remove_dir(&link);
    assert_eq!(mark, Some(Mark::UnsignedOutside(through)));
    assert!(
        refusal
            .expect("undo refuses")
            .contains("outside the library folder")
    );
}

/// Release review 1.8.0, 14: a run of File its parts with no signature that listed a new note
/// in a library file outside the library is marked as blocked, as undo refuses it. One that
/// listed none names no library file undo would write, and is marked as before.
#[test]
fn an_unsigned_run_of_parts_is_blocked_when_the_file_it_listed_a_note_in_leads_outside() {
    let m = made("standing-parts-links", true);
    let mut record = unsigned(&m);
    record.kind = runs::Kind::Parts;
    record.group.file = m.dir.join("elsewhere").join("Trips.md");
    assert_eq!(
        of(&record, &m.library),
        Some(Mark::Unsigned),
        "no note listed: no library file is written"
    );
    record.version = runs::RECORD_VERSION_NEW_NOTES;
    record.notes.push(runs::NoteRec {
        path: m.file.with_file_name("made.md"),
        created: true,
        sha256: String::new(),
        ranges: Vec::new(),
        heading_shift: 0,
        title_added: false,
        sections: Vec::new(),
        line: "- [Made](Notes/made.md)".into(),
    });
    let mark = of(&record, &m.library).expect("a mark");
    assert!(matches!(mark, Mark::UnsignedOutside(_)), "{mark:?}");
    assert!(
        runs::prepare(&record, &m.library).refusal.is_some(),
        "undo refuses it too"
    );
}
