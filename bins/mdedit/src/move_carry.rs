//! Group move preview using the checked group listings. Adapted from toolkit 9d016e82.
//! The toolkit still validates and writes the approved move.
use crate::app::disk_scan::{Revisions, charge};
use crate::library_pane::read_regular_bounded;
use mdshared_app::{
    library::Library,
    moves::{Carried, Carry, FileKind, PATH_MAX_CHARS, Plan, Verdict},
    paths::canonical_or_absolute as canon,
    runs::{self, DIGEST_MAX_BYTES},
    wikilink::{self, LinkSyntax},
};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
const USERS_MAX: usize = 10_000;
pub(crate) const OWNERSHIP_BYTES_MAX: usize = 128 * 1024 * 1024;
const TEXT_MAX: usize = 8 * 1024 * 1024;
fn resolve(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    for part in rel.split(seps) {
        match part {
            "" | "." => {}
            ".." => {
                if !out.pop() {
                    return None;
                }
            }
            p => {
                let mut c = Path::new(p).components();
                match (c.next(), c.next()) {
                    (Some(Component::Normal(_)), None) => out.push(p),
                    _ => return None,
                }
            }
        }
    }
    Some(out)
}
fn lower_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}
fn in_the_way(dir: &Path) -> Option<String> {
    for a in dir.ancestors() {
        match std::fs::symlink_metadata(a) {
            Ok(m) if m.is_dir() => return None,
            Ok(_) => {
                return Some(
                    a.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| a.display().to_string()),
                );
            }
            Err(_) => {}
        }
    }
    None
}
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || canon(a) == canon(b) || crate::docs::same_file_identity(a, b).unwrap_or(false)
}
fn find_carried<'a>(
    files: &'a [Carried],
    path: &Path,
    budget: &mut usize,
) -> std::io::Result<Option<&'a Carried>> {
    for picture in files {
        charge(budget)?;
        if same_file(&picture.from, path) {
            return Ok(Some(picture));
        }
    }
    Ok(None)
}

fn place_of_row<'a>(
    rows: &'a [(PathBuf, PathBuf)],
    path: &'a Path,
    budget: &mut usize,
) -> std::io::Result<&'a Path> {
    for (from, to) in rows {
        charge(budget)?;
        if same_file(from, path) {
            return Ok(to);
        }
    }
    Ok(path)
}

struct Link {
    target: PathBuf,
    relative: String,
}
fn links(text: &str, base: &Path) -> Vec<Link> {
    let mut links = Vec::new();
    wikilink::scan(text, |f| {
        if matches!(f.syntax, LinkSyntax::Inline | LinkSyntax::Definition)
            && let Some((relative, _)) = wikilink::relative_destination(
                f.target.split(['#', '?']).next().unwrap_or_default(),
            )
            && let Some(target) = resolve(base, &relative)
        {
            links.push(Link { target, relative });
        }
        true
    });
    links
}
fn note_text(path: &Path) -> Option<String> {
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    String::from_utf8(read_regular_bounded(path, TEXT_MAX).ok()?).ok()
}
struct Users {
    links: HashMap<crate::docs::FileIdentity, HashSet<PathBuf>>,
    names: HashMap<String, HashSet<PathBuf>>,
    /// Every file could be read: without it, nothing is said to have one user.
    pub complete: bool,
}

impl Users {
    /// Reads `files` (each once, a missing one passed over) for their links.
    fn read(
        files: &[PathBuf],
        stop: &AtomicBool,
        revisions: &mut Revisions,
        mut remaining: usize,
        budget: &mut usize,
    ) -> Users {
        let mut users = Users {
            links: HashMap::new(),
            names: HashMap::new(),
            complete: true,
        };
        let mut seen = HashSet::new();
        'files: for file in files {
            if stop.load(Ordering::Acquire) {
                users.complete = false;
                break;
            }
            if charge(budget).is_err() {
                users.complete = false;
                break;
            }
            if revisions
                .watch(file)
                .and_then(|()| revisions.watch_target(file))
                .is_err()
            {
                users.complete = false;
                continue;
            }
            let canonical = canon(file);
            // Relative links depend on the directory the note is opened through.
            if !seen.insert((canonical.clone(), file.parent().map(canon))) {
                continue;
            }
            if seen.len() > USERS_MAX {
                users.complete = false;
                break;
            }
            match std::fs::metadata(file) {
                Ok(meta) if !meta.is_file() => {
                    users.complete = false;
                    continue;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => {
                    users.complete = false;
                    continue;
                }
                Ok(_) => {}
            }
            let bytes = match read_regular_bounded(file, TEXT_MAX.min(remaining)) {
                Ok(bytes) => bytes,
                Err(e) => {
                    users.complete = false;
                    if remaining < TEXT_MAX && e.kind() == std::io::ErrorKind::FileTooLarge {
                        revisions.ownership_limit_hit = true;
                        break;
                    }
                    continue;
                }
            };
            remaining -= bytes.len();
            revisions.note_bytes(file, &bytes);
            let (text, invalid) = mdshared_app::files::decode(&bytes);
            if invalid || text.contains('\0') {
                users.complete = false;
                continue;
            }
            let base = file.parent().unwrap_or(Path::new(""));
            for l in links(&text, base) {
                if charge(budget).is_err() {
                    users.complete = false;
                    break 'files;
                }
                match revisions.watch_target(&l.target) {
                    Ok(Some(id)) => {
                        users.links.entry(id).or_default().insert(canonical.clone());
                    }
                    Ok(None) => {}
                    Err(_) => users.complete = false,
                }
            }
            wikilink::scan(&text, |f| {
                if let LinkSyntax::Wiki { .. } = f.syntax
                    && let Some(t) = wikilink::parse_target(f.target)
                {
                    let name = t
                        .note
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_lowercase();
                    if !name.is_empty() {
                        users
                            .names
                            .entry(name)
                            .or_default()
                            .insert(canonical.clone());
                    }
                }
                true
            });
        }
        users
    }

    pub fn others(&self, target: &Path, note: &Path) -> bool {
        let name = lower_name(target);
        let stem = target
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let note = canon(note);
        let other = |paths: &HashSet<PathBuf>| paths.iter().any(|p| p != &note);
        self.names.get(&name).is_some_and(other)
            || self.names.get(&stem).is_some_and(other)
            || crate::docs::path_identity(target)
                .map_or(true, |id| self.links.get(&id).is_some_and(other))
    }
}
#[cfg(test)]
pub fn carry(plan: &mut Plan, library: &Library) {
    let mut budget = usize::MAX;
    carry_checked(
        plan,
        library,
        &AtomicBool::new(false),
        &mut Revisions::default(),
        &mut budget,
    );
}

pub fn carry_checked(
    plan: &mut Plan,
    library: &Library,
    stop: &AtomicBool,
    revisions: &mut Revisions,
    budget: &mut usize,
) {
    if plan.blocked.is_some() {
        return;
    }
    // Each note that can move, its text and its links.
    let mut notes: Vec<(usize, Vec<Link>)> = Vec::new();
    let mut folders: Vec<PathBuf> = Vec::new();
    for (i, row) in plan.rows.iter().enumerate() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        if row.kind != FileKind::Note || row.verdict.blocked() {
            continue;
        }
        let Some(base) = row.from.parent() else {
            continue;
        };
        // A note that is not UTF-8 is not rewritten: its links stay as they are.
        if revisions.watch(&row.from).is_err() {
            continue;
        }
        let Some(text) = note_text(&row.from) else {
            continue;
        };
        let found = links(&text, base);
        if found.is_empty() {
            continue;
        }
        folders.push(base.to_path_buf());
        folders.extend(
            found
                .iter()
                .filter_map(|l| l.target.parent().map(Path::to_path_buf)),
        );
        notes.push((i, found));
    }
    if notes.is_empty() {
        return;
    }
    // Who else links to what.
    let mut users = Vec::new();
    for group in &library.groups {
        if stop.load(Ordering::Acquire) {
            return;
        }
        users.push(group.file.clone());
        users.extend(group.entries.iter().map(|entry| entry.path.clone()));
    }
    folders.sort();
    folders.dedup();
    let mut complete = true;
    for dir in &folders {
        match revisions.watch_directory(dir, budget) {
            Ok(paths) => users.extend(paths),
            Err(_) => complete = false,
        }
        if *budget == 0 || stop.load(Ordering::Acquire) {
            return;
        }
    }
    let mut index = Users::read(&users, stop, revisions, OWNERSHIP_BYTES_MAX, budget);
    index.complete &= complete;
    let runs_dir = canon(&plan.library.join(runs::RUNS_DIR));
    // Every name the plan already takes, so two files never go to one.
    let mut taken: HashSet<PathBuf> = plan.rows.iter().map(|r| r.to.clone()).collect();
    let place_of_rows: Vec<(PathBuf, PathBuf)> = plan
        .rows
        .iter()
        .filter(|r| !r.verdict.blocked())
        .map(|r| (r.from.clone(), r.to.clone()))
        .collect();
    for (i, found) in notes {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let (from, to) = (plan.rows[i].from.clone(), plan.rows[i].to.clone());
        let (Some(from_dir), Some(to_dir)) = (from.parent(), to.parent()) else {
            continue;
        };
        let mut carry = Carry::default();
        let mut verdict: Option<Verdict> = None;
        for link in &found {
            if charge(budget).is_err() || stop.load(Ordering::Acquire) {
                return;
            }
            let t = &link.target;
            match find_carried(&carry.files, t, budget) {
                Ok(Some(_)) => continue,
                Ok(None) => {}
                Err(_) => return,
            }
            let plain = std::fs::symlink_metadata(t).is_ok_and(|m| {
                m.is_file() && !m.file_type().is_symlink() && m.len() <= DIGEST_MAX_BYTES
            });
            let canonical = canon(t);
            let Ok(rel) = canonical.strip_prefix(canon(from_dir)) else {
                continue;
            };
            let sole = index.complete
                && plain
                && !crate::docs::is_markdown_name(t)
                && !canonical.starts_with(&runs_dir)
                && !index.others(t, &from);
            if !sole {
                continue;
            }
            if revisions.watch(t).is_err() {
                continue;
            }
            let Ok(bytes) = read_regular_bounded(t, DIGEST_MAX_BYTES as usize) else {
                continue;
            };
            let dest = to_dir.join(rel);
            if verdict.is_none() {
                let name = t
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if std::fs::symlink_metadata(&dest).is_ok() || taken.contains(&dest) {
                    verdict = Some(Verdict::CarriedTaken(name));
                } else if dest.to_string_lossy().chars().count() > PATH_MAX_CHARS {
                    verdict = Some(Verdict::TooLong(dest.to_string_lossy().chars().count()));
                } else if let Some(blocker) = dest.parent().and_then(in_the_way) {
                    verdict = Some(Verdict::InTheWay(blocker));
                }
            }
            taken.insert(dest.clone());
            carry.files.push(Carried {
                from: t.clone(),
                to: dest,
                len: bytes.len() as u64,
                sha256: mdshared_app::update::sha256_hex(&bytes),
            });
        }
        // How many of its links change: those to what stays, and to notes that move too.
        for link in &found {
            let now = match find_carried(&carry.files, &link.target, budget) {
                Ok(Some(picture)) => picture.to.as_path(),
                Ok(None) => match place_of_row(&place_of_rows, &link.target, budget) {
                    Ok(path) => path,
                    Err(_) => return,
                },
                Err(_) => return,
            };
            let exists = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir());
            if (exists(&link.target) || exists(now))
                && !resolve(to_dir, &link.relative).is_some_and(|p| same_file(&p, now))
            {
                carry.rewrites += 1;
            }
        }
        let row = &mut plan.rows[i];
        if let Some(v) = verdict {
            row.verdict = v;
            row.ticked = false;
        }
        row.carry = Some(carry);
    }
}

#[test]
fn ownership_scan_names_the_size_limit_when_it_can_no_longer_read_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("a.md");
    let last = dir.path().join("b.md");
    std::fs::write(&first, "abcd").unwrap();
    std::fs::write(&last, "efgh").unwrap();
    let mut revisions = Revisions::default();
    let mut budget = usize::MAX;
    let index = Users::read(
        &[first, last],
        &AtomicBool::new(false),
        &mut revisions,
        6,
        &mut budget,
    );
    assert!(!index.complete);
    assert!(revisions.ownership_limit_hit);
}

#[test]
fn every_row_search_comparison_spends_the_move_allowance() {
    let rows: Vec<_> = (0..3)
        .map(|i| {
            (
                PathBuf::from(format!("from-{i}")),
                PathBuf::from(format!("to-{i}")),
            )
        })
        .collect();
    assert!(place_of_row(&rows, &rows[2].0, &mut 2).is_err());
    assert_eq!(place_of_row(&rows, &rows[2].0, &mut 3).unwrap(), &rows[2].1);
}
