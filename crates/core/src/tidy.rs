// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Rules that put the files of a folder where they belong: which go where. Nothing is moved
//! here.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::entry::{Entry, EntryKind};
use crate::filetype::{FileKind, kind_for_extension};

/// A file changed since is left alone: it may still be written, or just about to be used.
pub const SETTLED: Duration = Duration::from_mins(5);
/// `FILE_ATTRIBUTE_HIDDEN` and `FILE_ATTRIBUTE_SYSTEM`.
const ATTR_HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
const DAY: Duration = Duration::from_hours(24);

/// The files a [`Rule`] is for, by what they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Every file.
    #[default]
    Any,
    /// Pictures.
    Images,
    /// Video.
    Video,
    /// Music and other sound.
    Audio,
    /// Documents, spreadsheets, slides, text.
    Documents,
    /// Archives and disk images.
    Archives,
    /// Programs and installers.
    Programs,
}

impl What {
    /// Every one.
    pub const ALL: [Self; 7] = [
        Self::Any,
        Self::Images,
        Self::Video,
        Self::Audio,
        Self::Documents,
        Self::Archives,
        Self::Programs,
    ];

    fn holds(self, ext: &str) -> bool {
        let kind = kind_for_extension(ext);
        match self {
            Self::Any => true,
            Self::Images => kind == FileKind::Image,
            Self::Video => kind == FileKind::Video,
            Self::Audio => kind == FileKind::Audio,
            Self::Documents => matches!(
                kind,
                FileKind::Document
                    | FileKind::Pdf
                    | FileKind::Spreadsheet
                    | FileKind::Presentation
                    | FileKind::Text
            ),
            Self::Archives => matches!(kind, FileKind::Archive | FileKind::DiskImage),
            Self::Programs => {
                kind == FileKind::Executable || matches!(ext, "msi" | "msix" | "appx")
            }
        }
    }
}

/// Which files go to a folder: those of one of its kinds or endings, which also have the name and
/// the age it asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, from = "Stored")]
pub struct Rule {
    /// In use.
    pub on: bool,
    /// The kinds of files.
    pub kinds: Vec<What>,
    /// Endings ("json", "tar.gz"), lowercase and without the first dot. A file whose ending a rule
    /// names goes by that rule, before any that is for its kind.
    pub exts: Vec<String>,
    /// Words separated by commas: the name has one of them. Empty: any name.
    pub words: String,
    /// Not changed for this many days; 0: any.
    pub days: u32,
    /// The folder they go to. Empty: the rule does nothing.
    pub to: PathBuf,
}

/// A rule as `tidy.json` has it: until version 2 with one kind, and the endings among the words.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Stored {
    on: bool,
    what: Option<What>,
    kinds: Vec<What>,
    exts: Vec<String>,
    words: String,
    days: u32,
    to: PathBuf,
}

impl From<Stored> for Rule {
    fn from(stored: Stored) -> Self {
        let mut rule = Self {
            on: stored.on,
            kinds: stored.kinds,
            exts: stored.exts,
            words: stored.words,
            days: stored.days,
            to: stored.to,
        };
        if let Some(what) = stored.what {
            let ending = |word: &str| word.trim().trim_start_matches('*').starts_with('.');
            let mut words = rule.words.split(',').filter(|word| !word.trim().is_empty());
            let only_endings = words.clone().next().is_some() && words.all(ending);
            if only_endings {
                rule.exts = endings(&std::mem::take(&mut rule.words));
            }
            let narrowed = only_endings || !rule.words.is_empty() || rule.days > 0;
            if what != What::Any || !narrowed {
                rule.kinds = vec![what];
            }
        }
        rule
    }
}

/// The endings in what the user typed: ".json, *.XML csv" is `json`, `xml` and `csv`.
pub fn endings(typed: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for part in typed.split([',', ';', ' ', '\t']) {
        let part = part.trim_start_matches(['*', '.']).to_lowercase();
        if !part.is_empty() && !found.contains(&part) {
            found.push(part);
        }
    }
    found
}

impl Rule {
    /// It says which files it is for; one that doesn't moves none.
    pub fn says_which(&self) -> bool {
        !self.kinds.is_empty()
            || !self.exts.is_empty()
            || !self.words.trim().is_empty()
            || self.days > 0
    }

    fn names_ending_of(&self, entry: &Entry) -> bool {
        let name = entry.name.to_lowercase();
        self.exts.iter().any(|ext| {
            name.strip_suffix(ext.as_str())
                .is_some_and(|rest| rest.ends_with('.'))
        })
    }

    fn holds(&self, entry: &Entry, now: SystemTime) -> bool {
        if !self.on || self.to.as_os_str().is_empty() || !self.says_which() {
            return false;
        }
        let of_a_kind = (self.kinds.is_empty() && self.exts.is_empty())
            || self.kinds.iter().any(|kind| kind.holds(entry.extension()))
            || self.names_ending_of(entry);
        if !of_a_kind {
            return false;
        }
        let name = entry.name.to_lowercase();
        let words = self.words.to_lowercase();
        let mut words = words
            .split(',')
            .map(|word| word.trim().trim_start_matches('*'))
            .filter(|word| !word.is_empty())
            .peekable();
        let named = words.peek().is_none()
            || words.any(|word| {
                if word.starts_with('.') {
                    name.ends_with(word)
                } else {
                    name.contains(word)
                }
            });
        named && (self.days == 0 || age(entry, now).is_some_and(|age| age >= DAY * self.days))
    }
}

/// The rule of `rules` that `entry` goes by: the first that names its ending, else the first that
/// holds.
fn rule_for(entry: &Entry, rules: &[Rule], now: SystemTime) -> Option<usize> {
    let holds = |rule: &Rule| rule.holds(entry, now);
    rules
        .iter()
        .position(|rule| rule.names_ending_of(entry) && holds(rule))
        .or_else(|| rules.iter().position(holds))
}

/// The endings of the files of `entries` that no rule moves, with how many have each: the most
/// frequent first.
pub fn without_rule(entries: &[Entry], rules: &[Rule], now: SystemTime) -> Vec<(String, usize)> {
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries {
        let ext = entry.extension();
        if !ext.is_empty() && is_whole(entry, now) && rule_for(entry, rules, now).is_none() {
            *found.entry(ext.to_lowercase()).or_default() += 1;
        }
    }
    let mut found: Vec<_> = found.into_iter().collect();
    found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    found
}

/// How long ago the file last changed or came here; `None` if unknown or in the future.
fn age(entry: &Entry, now: SystemTime) -> Option<Duration> {
    now.duration_since(entry.modified.max(entry.created)?).ok()
}

/// Whether the file may be moved at all: not one in the cloud only, hidden, or half downloaded.
fn is_whole(entry: &Entry, now: SystemTime) -> bool {
    entry.kind == EntryKind::File
        && !entry.is_cloud_placeholder()
        && entry.attributes & ATTR_HIDDEN_OR_SYSTEM == 0
        && !entry.name.starts_with(['.', '~'])
        && !matches!(
            entry.extension(),
            "crdownload" | "part" | "partial" | "tmp" | "download" | "opdownload" | "aria2" | "!ut"
        )
        && age(entry, now).is_some_and(|age| age >= SETTLED)
}

/// A file that would move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// Where it is.
    pub from: PathBuf,
    /// The folder it goes to.
    pub to: PathBuf,
    /// What it takes.
    pub bytes: u64,
    /// The rule that says so, by its place among them.
    pub rule: usize,
}

/// Where the files `entries` of `folder` go by `rules`. One that is there already stays.
pub fn plan(folder: &Path, entries: &[Entry], rules: &[Rule], now: SystemTime) -> Vec<Move> {
    let home = crate::path::key(folder);
    // Firefox keeps the place of a download with an empty file beside the one it writes.
    let coming: HashSet<String> = entries
        .iter()
        .filter_map(|entry| Some(entry.name.to_lowercase().strip_suffix(".part")?.to_owned()))
        .collect();
    entries
        .iter()
        .filter(|entry| is_whole(entry, now) && !coming.contains(&entry.name.to_lowercase()))
        .filter_map(|entry| {
            let rule = rule_for(entry, rules, now)?;
            let to = rules[rule].to.clone();
            (crate::path::key(&to) != home).then(|| Move {
                from: folder.join(&*entry.name),
                to,
                bytes: entry.size,
                rule,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + DAY * 1000
    }

    fn file(name: &str, days_old: u32) -> Entry {
        let at = now() - DAY * days_old - Duration::from_hours(1);
        Entry::new(name, EntryKind::File, 5, Some(at), 0)
    }

    /// Of one kind; `Any` with words or days is of none in particular.
    fn rule(what: What, words: &str, days: u32, to: &str) -> Rule {
        let any = what == What::Any && !(words.is_empty() && days == 0);
        Rule {
            on: true,
            kinds: if any { Vec::new() } else { vec![what] },
            exts: Vec::new(),
            words: words.into(),
            days,
            to: to.into(),
        }
    }

    fn went(entries: &[Entry], rules: &[Rule]) -> Vec<(String, String)> {
        plan(Path::new("down"), entries, rules, now())
            .into_iter()
            .map(|m| {
                let name = m.from.file_name().unwrap().to_string_lossy().into_owned();
                (name, m.to.to_string_lossy().into_owned())
            })
            .collect()
    }

    fn pairs(of: &[(&str, &str)]) -> Vec<(String, String)> {
        of.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn the_first_rule_that_holds_says_where() {
        let rules = [
            rule(What::Any, "factura, *.xml", 0, "bills"),
            rule(What::Images, "", 0, "pictures"),
            rule(What::Any, "", 30, "old"),
        ];
        let files = [
            file("Factura enero.PDF", 1),
            file("a.XML", 1),
            file("factura.png", 1),
            file("b.png", 1),
            file("c.zip", 1),
            file("d.zip", 31),
        ];
        assert_eq!(
            went(&files, &rules),
            pairs(&[
                ("Factura enero.PDF", "bills"),
                ("a.XML", "bills"),
                ("factura.png", "bills"),
                ("b.png", "pictures"),
                ("d.zip", "old"),
            ])
        );
    }

    #[test]
    fn what_is_still_coming_or_not_whole_stays() {
        let mut fresh = file("now.png", 0);
        fresh.modified = Some(now() - Duration::from_mins(1));
        let mut hidden = file("hidden.png", 9);
        hidden.attributes = 0x2;
        let mut cloud = file("cloud.png", 9);
        cloud.attributes = 0x0040_0000;
        assert!(cloud.is_cloud_placeholder());
        let folder = Entry::new("d.png", EntryKind::Dir, 0, Some(now() - DAY * 9), 0);
        let files = [
            fresh,
            hidden,
            cloud,
            folder,
            file("film.mp4.crdownload", 9),
            file("Setup.exe", 9),
            file("setup.exe.part", 9),
            file("~$letter.docx", 9),
        ];
        assert_eq!(went(&files, &[rule(What::Any, "", 0, "x")]), []);
    }

    #[test]
    fn a_rule_that_is_off_or_leads_nowhere_does_nothing() {
        let mut off = rule(What::Any, "", 0, "x");
        off.on = false;
        let rules = [
            off,
            rule(What::Any, "", 0, ""),
            rule(What::Any, "", 0, "down"),
            rule(What::Any, "", 0, "after"),
        ];
        assert_eq!(went(&[file("a.txt", 1)], &rules), []);
    }

    /// The user's own case: `.json` is no document by its kind, and goes there all the same.
    #[test]
    fn a_rule_takes_its_kinds_and_its_endings() {
        let mut documents = rule(What::Documents, "", 0, "documents");
        documents.exts = endings(".json, *.XML  tar.gz;.json");
        assert_eq!(documents.exts, ["json", "xml", "tar.gz"]);
        let mut two = rule(What::Images, "", 0, "seen");
        two.kinds.push(What::Video);
        let rules = [two, rule(What::Archives, "", 0, "zips"), documents];
        let files = [
            file("a.json", 1),
            file("b.PDF", 1),
            file("c.xml", 1),
            // The ending named wins over the kind of a rule before it.
            file("d.tar.gz", 1),
            file("e.gz", 1),
            file("f.mp4", 1),
            file("json", 1),
            file("g.rs", 1),
            file("h.rs", 1),
            file("i.psd1", 1),
        ];
        assert_eq!(
            went(&files, &rules),
            pairs(&[
                ("a.json", "documents"),
                ("b.PDF", "documents"),
                ("c.xml", "documents"),
                ("d.tar.gz", "documents"),
                ("e.gz", "zips"),
                ("f.mp4", "seen"),
            ])
        );
        assert_eq!(
            without_rule(&files, &rules, now()),
            [("rs".to_owned(), 2), ("psd1".to_owned(), 1)]
        );
    }

    #[test]
    fn a_rule_that_doesnt_say_which_moves_nothing() {
        let empty = Rule {
            on: true,
            to: "x".into(),
            ..Rule::default()
        };
        assert!(!empty.says_which());
        assert_eq!(went(&[file("a.txt", 1)], &[empty]), []);
    }

    #[test]
    fn rules_of_the_first_version_are_read() {
        let read = |json: &str| -> Rule { serde_json::from_str(json).unwrap() };
        let plain = read(r#"{"on":true,"what":"documents","words":"","days":0,"to":"d"}"#);
        assert_eq!(plain.kinds, [What::Documents]);
        let with = read(r#"{"on":true,"what":"documents","words":".json, *.xml","to":"d"}"#);
        assert_eq!(with.kinds, [What::Documents]);
        assert_eq!(with.exts, ["json", "xml"]);
        assert_eq!(with.words, "");
        let any = read(r#"{"on":true,"what":"any","words":"factura, .xml","to":"d"}"#);
        assert_eq!((any.kinds.len(), any.words.as_str()), (0, "factura, .xml"));
        let all = read(r#"{"on":true,"what":"any","to":"d"}"#);
        assert_eq!(all.kinds, [What::Any]);
        let again: Rule = serde_json::from_str(&serde_json::to_string(&with).unwrap()).unwrap();
        assert_eq!(again, with);
    }
}
