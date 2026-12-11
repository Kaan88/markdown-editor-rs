//! The AI task window's prompt history (D-312): the last instructions run, per task kind, newest
//! first, kept in `prompt-history.txt` beside `ai-prompts.md`. Read only when the list first
//! opens; never sent anywhere.
//!
//! The file is one line per instruction, `kind<TAB>seconds<TAB>text`, the text with `\`, a tab
//! and a line break escaped. Anything else is skipped: a damaged file reads as what can still be
//! read of it, or as empty, and nothing in here can panic on it.

use crate::ai::PromptKind;

/// The file, beside settings.ini.
pub const FILE: &str = "prompt-history.txt";
/// The most instructions kept for one kind.
pub const MAX: usize = 10;
/// The file is read up to this size; a larger one reads as empty. It is above the most a full
/// history can take ([`MAX`] lines of [`MAX_LINE`] for each kind, and the header: about 392 KiB),
/// so a history this code wrote always reads back.
pub const MAX_BYTES: u64 = 512 * 1024;
/// The most characters of one instruction kept.
const MAX_CHARS: usize = 2000;
/// The most bytes one line of the file can take: the longest kind word ("rewrite"), a tab, the
/// longest number (`i64::MIN`), a tab, the text (a character is at most four bytes, escaped or
/// not) and the line break.
const MAX_LINE: usize = 7 + 1 + 20 + 1 + 4 * MAX_CHARS + 1;
const HEADER: &str = "# mdedit prompt history: kind, seconds since 1970, instruction; newest first";
const _: () = assert!((KINDS.len() * MAX * MAX_LINE + HEADER.len() + 1) as u64 <= MAX_BYTES);

/// The kinds a history is kept for, in the file's order.
const KINDS: [PromptKind; 5] = [
    PromptKind::Notes,
    PromptKind::File,
    PromptKind::Split,
    PromptKind::Rewrite,
    PromptKind::Parts,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub text: String,
    /// When it was run, in seconds since 1970 (UTC).
    pub at: i64,
}

/// Every kind's list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    lists: [Vec<Entry>; 5],
}

fn slot(kind: PromptKind) -> Option<usize> {
    KINDS.iter().position(|k| *k == kind)
}

fn kind_of(word: &str) -> Option<PromptKind> {
    KINDS.iter().copied().find(|k| k.word() == word)
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// What is kept of an instruction: trimmed, at most [`MAX_CHARS`] characters.
fn kept(text: &str) -> String {
    text.trim().chars().take(MAX_CHARS).collect()
}

impl History {
    /// Reads the file's text. A line that does not read is skipped; a list stops at [`MAX`].
    pub fn parse(text: &str) -> History {
        let mut h = History::default();
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let mut parts = line.splitn(3, '\t');
            let (Some(word), Some(secs), Some(body)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some(i) = kind_of(word.trim()).and_then(slot) else {
                continue;
            };
            let Ok(at) = secs.trim().parse::<i64>() else {
                continue;
            };
            let text = kept(&unescape(body));
            let list = &mut h.lists[i];
            if text.is_empty() || list.len() >= MAX || list.iter().any(|e| e.text == text) {
                continue;
            }
            list.push(Entry { text, at });
        }
        h
    }

    /// The file's text.
    pub fn to_text(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for (kind, list) in KINDS.iter().zip(&self.lists) {
            for e in list {
                out.push_str(kind.word());
                out.push('\t');
                out.push_str(&e.at.to_string());
                out.push('\t');
                out.push_str(&escape(&e.text));
                out.push('\n');
            }
        }
        out
    }

    /// The list of `kind`, newest first.
    pub fn list(&self, kind: PromptKind) -> &[Entry] {
        slot(kind).map_or(&[], |i| &self.lists[i])
    }

    /// An instruction run now: at the top of its kind's list, an earlier copy taken out, the
    /// oldest dropped past [`MAX`]. False for an empty instruction or a kind with no list.
    pub fn record(&mut self, kind: PromptKind, text: &str, at: i64) -> bool {
        let text = kept(text);
        let Some(i) = slot(kind).filter(|_| !text.is_empty()) else {
            return false;
        };
        let list = &mut self.lists[i];
        list.retain(|e| e.text != text);
        list.insert(0, Entry { text, at });
        list.truncate(MAX);
        true
    }

    /// Takes the `index`th line of `kind`'s list out.
    pub fn remove(&mut self, kind: PromptKind, index: usize) -> bool {
        match slot(kind) {
            Some(i) if index < self.lists[i].len() => {
                self.lists[i].remove(index);
                true
            }
            _ => false,
        }
    }

    /// Empties `kind`'s list; the others stay.
    pub fn clear(&mut self, kind: PromptKind) {
        if let Some(i) = slot(kind) {
            self.lists[i].clear();
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// When a line was run, as the list says it: "today", "yesterday", or "28 Nov". `offset_minutes`
/// is the local clock's distance ahead of UTC.
pub fn when(at: i64, now: i64, offset_minutes: i32) -> String {
    let day = |secs: i64| {
        secs.saturating_add(i64::from(offset_minutes) * 60)
            .div_euclid(86_400)
    };
    match day(now).saturating_sub(day(at)) {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        _ => {
            let c = mdshared_app::fmt::Civil::from_unix(at, offset_minutes);
            let month = MONTHS
                .get(usize::from(c.month).saturating_sub(1))
                .copied()
                .unwrap_or("");
            format!("{} {month}", c.day)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    #[test]
    fn a_run_goes_to_the_top_and_reads_back() {
        let mut h = History::default();
        assert!(h.record(PromptKind::Parts, "  first  ", 10));
        assert!(h.record(PromptKind::Parts, "second", 20));
        let texts: Vec<&str> = h
            .list(PromptKind::Parts)
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(texts, ["second", "first"]);
        assert_eq!(History::parse(&h.to_text()), h);
    }

    #[test]
    fn a_repeat_moves_to_the_top_once() {
        let mut h = History::default();
        h.record(PromptKind::File, "a", 1);
        h.record(PromptKind::File, "b", 2);
        h.record(PromptKind::File, "a", 3);
        let list = h.list(PromptKind::File);
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0],
            Entry {
                text: "a".into(),
                at: 3
            }
        );
        assert_eq!(list[1].text, "b");
    }

    #[test]
    fn a_list_keeps_ten() {
        let mut h = History::default();
        for i in 0..15 {
            h.record(PromptKind::Rewrite, &format!("p{i}"), i);
        }
        let list = h.list(PromptKind::Rewrite);
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0].text, "p14");
        assert_eq!(list[MAX - 1].text, "p5");
        // A file with more than ten reads ten.
        let mut long = String::new();
        for i in 0..15 {
            long.push_str(&format!("rewrite\t{i}\tq{i}\n"));
        }
        assert_eq!(History::parse(&long).list(PromptKind::Rewrite).len(), MAX);
    }

    #[test]
    fn each_kind_has_its_own_list() {
        let mut h = History::default();
        h.record(PromptKind::Parts, "parts one", 1);
        h.record(PromptKind::Split, "split one", 2);
        assert_eq!(h.list(PromptKind::Parts).len(), 1);
        assert_eq!(h.list(PromptKind::Split)[0].text, "split one");
        assert!(h.list(PromptKind::File).is_empty());
        assert!(!h.record(PromptKind::Other, "x", 3));
        assert!(!h.record(PromptKind::Parts, "   ", 3));
        h.clear(PromptKind::Parts);
        assert!(h.list(PromptKind::Parts).is_empty());
        assert_eq!(h.list(PromptKind::Split).len(), 1);
        assert!(h.remove(PromptKind::Split, 0));
        assert!(!h.remove(PromptKind::Split, 0));
    }

    #[test]
    fn escapes_read_back() {
        let mut h = History::default();
        h.record(PromptKind::Notes, "a\tb\\n c\nd", 5);
        let back = History::parse(&h.to_text());
        assert_eq!(back.list(PromptKind::Notes)[0].text, "a\tb\\n c\nd");
    }

    #[test]
    fn a_damaged_file_reads_what_it_can() {
        let text = "garbage\n\tno kind\nparts\tnot a number\tx\nparts\t5\t\nweird\t1\tx\n\
                    parts\t7\tkept\\\nparts\t-9223372036854775808\tlow\n\u{0}\u{FFFF}\t\t\n";
        let h = History::parse(text);
        let texts: Vec<&str> = h
            .list(PromptKind::Parts)
            .iter()
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(texts, ["kept\\", "low"]);
        assert_eq!(History::parse(""), History::default());
        // Any bytes at all: never a panic.
        let bytes: Vec<u8> = (0..=255u8).cycle().take(4000).collect();
        let _ = History::parse(&String::from_utf8_lossy(&bytes));
        let _ = when(i64::MIN, i64::MAX, i32::MIN);
        let _ = when(i64::MAX, i64::MIN, i32::MAX);
    }

    /// The worst a full history can be: every list full, every line the longest kind word and
    /// number and the most characters, each four bytes. It reads back whole.
    fn worst_case() -> History {
        let mut h = History::default();
        for kind in KINDS {
            for i in 0..MAX {
                let first = char::from_u32(0x1F600 + i as u32).unwrap_or('x');
                let text: String = std::iter::once(first)
                    .chain(std::iter::repeat_n('\u{1F642}', MAX_CHARS - 1))
                    .collect();
                assert!(h.record(kind, &text, i64::MIN));
            }
        }
        h
    }

    #[test]
    fn a_full_history_of_long_instructions_fits_the_size_read() {
        let h = worst_case();
        for kind in KINDS {
            assert_eq!(h.list(kind).len(), MAX);
        }
        let text = h.to_text();
        assert!(text.len() > 64 * 1024, "the case is past the old limit");
        assert!(text.len() as u64 <= MAX_BYTES, "{} bytes", text.len());
        assert_eq!(History::parse(&text), h);
        // Escaped characters take two bytes each, fewer than the four above.
        let mut e = History::default();
        e.record(PromptKind::Rewrite, &"\\".repeat(MAX_CHARS), i64::MIN);
        let line = e.to_text().lines().nth(1).map_or(0, |l| l.len() + 1);
        assert!(line <= MAX_LINE);
    }

    #[test]
    fn dates_read_today_yesterday_or_the_day() {
        // 2026-12-01 12:00 UTC.
        let now = 1_796_126_400;
        assert_eq!(when(now - 3600, now, 0), "today");
        assert_eq!(when(now - DAY, now, 0), "yesterday");
        assert_eq!(when(now - 3 * DAY, now, 0), "28 Nov");
        // 22:30 UTC the day before is yesterday in UTC, but 01:30 today three hours ahead.
        let late = now - 13 * 3600 - 1800;
        assert_eq!(when(late, now, 0), "yesterday");
        assert_eq!(when(late, now, 180), "today");
    }
}
