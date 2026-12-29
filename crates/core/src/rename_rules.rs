// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! New names for many items at once, made from the ones they have by a few rules, and what would
//! be wrong with each. Nothing is renamed here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::path::{NameError, validate_file_name};

/// What becomes of the letters of a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Case {
    /// As they are.
    #[default]
    Keep,
    /// all small
    Lower,
    /// ALL LARGE
    Upper,
    /// Each Word
    Words,
}

/// Where the number goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Number {
    /// None.
    #[default]
    None,
    /// "001 name"
    Before,
    /// "name 001"
    After,
}

/// How names are made; the default leaves each as it is. The extension of a file always stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The same name for all; empty: each keeps its own.
    pub name: String,
    /// Text to look for in the name, in any letter case; empty: none.
    pub find: String,
    /// What takes its place.
    pub replace: String,
    /// Put before the name.
    pub prefix: String,
    /// Put after it.
    pub suffix: String,
    /// Letters.
    pub case: Case,
    /// The date each was last changed, first of all ("2026-12-29 name").
    pub date: bool,
    /// Numbers, in the order of the list.
    pub number: Number,
    /// The first of them.
    pub start: u32,
}

/// An item to rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is.
    pub path: PathBuf,
    /// A folder: all of its name is its name.
    pub is_dir: bool,
    /// When it last changed.
    pub changed: Option<SystemTime>,
}

/// Why an item can't have its new name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It isn't a name.
    Name(NameError),
    /// Something else in the folder has it.
    Taken,
    /// Another of the items gets it too.
    Twice,
}

/// What an item would be called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// Its name now.
    pub old: String,
    /// Its name then.
    pub new: String,
    /// Why not.
    pub problem: Option<Problem>,
}

impl Planned {
    /// Whether there is something to do and nothing against it.
    pub fn goes(&self) -> bool {
        self.problem.is_none() && self.old != self.new
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// `name` with each `find` in it, whatever its letter case, made `with`.
fn replaced(name: &str, find: &str, with: &str) -> String {
    let find: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    if find.is_empty() {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    'name: while let Some(first) = rest.chars().next() {
        let mut wanted = find.iter().copied();
        let mut next = wanted.next();
        for (at, c) in rest.char_indices() {
            for low in c.to_lowercase() {
                if next != Some(low) {
                    out.push(first);
                    rest = &rest[first.len_utf8()..];
                    continue 'name;
                }
                next = wanted.next();
            }
            if next.is_none() {
                out.push_str(with);
                rest = &rest[at + c.len_utf8()..];
                continue 'name;
            }
        }
        // The name ends in the middle of it.
        out.push_str(rest);
        break;
    }
    out
}

fn cased(name: &str, case: Case) -> String {
    match case {
        Case::Keep => name.to_owned(),
        Case::Lower => name.to_lowercase(),
        Case::Upper => name.to_uppercase(),
        Case::Words => {
            let mut out = String::with_capacity(name.len());
            let mut inside = false;
            for c in name.chars() {
                if inside {
                    out.extend(c.to_lowercase());
                } else {
                    out.extend(c.to_uppercase());
                }
                // "don't" is one word.
                inside = c.is_alphanumeric() || (inside && matches!(c, '\'' | '’'));
            }
            out
        }
    }
}

fn day(at: SystemTime) -> Option<String> {
    let at = jiff::Timestamp::try_from(at).ok()?;
    let date = at.to_zoned(jiff::tz::TimeZone::system()).date();
    Some(format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month(),
        date.day()
    ))
}

impl Rules {
    /// The name of `item`, the `ix`th of `count`.
    fn name(&self, item: &Item, ix: usize, count: usize) -> String {
        let old = name_of(&item.path);
        // ".gitignore" is all name.
        let cut = old.rfind('.').filter(|at| !item.is_dir && *at > 0);
        let (stem, ext) = old.split_at(cut.unwrap_or(old.len()));
        let own = if self.name.trim().is_empty() {
            stem
        } else {
            self.name.trim()
        };
        let name = cased(&replaced(own, &self.find, &self.replace), self.case);
        let mut out = String::new();
        if self.date
            && let Some(day) = item.changed.and_then(day)
        {
            out.push_str(&day);
            out.push(' ');
        }
        let last = u64::from(self.start) + count.saturating_sub(1) as u64;
        let wide = last.to_string().len().max(2);
        let number = format!("{:0wide$}", u64::from(self.start) + ix as u64);
        if self.number == Number::Before {
            out.push_str(&number);
            out.push(' ');
        }
        out.push_str(&self.prefix);
        out.push_str(&name);
        out.push_str(&self.suffix);
        if self.number == Number::After {
            out.push(' ');
            out.push_str(&number);
        }
        // Spaces around the name are never meant, and the system drops them.
        format!("{}{ext}", out.trim())
    }

    /// What each of `items` would be called where the folders they are in hold the names
    /// `taken` (lowercase), the items' own among them.
    ///
    /// A name another of the items has now is taken, even if that one gets another: they are
    /// renamed, and put back by an undo, one after the other.
    pub fn plan(&self, items: &[Item], taken: &HashMap<PathBuf, HashSet<String>>) -> Vec<Planned> {
        let names: Vec<(PathBuf, String, String)> = items
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                let folder = item
                    .path
                    .parent()
                    .unwrap_or_else(|| Path::new(""))
                    .to_path_buf();
                let new = self.name(item, ix, items.len());
                (folder, name_of(&item.path), new)
            })
            .collect();
        let mut given: HashMap<(&Path, String), usize> = HashMap::new();
        for (folder, _, new) in &names {
            *given.entry((folder, new.to_lowercase())).or_default() += 1;
        }
        names
            .iter()
            .map(|(folder, old, new)| {
                let low = new.to_lowercase();
                let there = taken.get(folder).is_some_and(|names| names.contains(&low));
                let problem = if let Err(err) = validate_file_name(new) {
                    Some(Problem::Name(err))
                } else if given[&(folder.as_path(), low.clone())] > 1 {
                    Some(Problem::Twice)
                } else if there && old.to_lowercase() != low {
                    Some(Problem::Taken)
                } else {
                    None
                };
                Planned {
                    old: old.clone(),
                    new: new.clone(),
                    problem,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<Item> {
        names
            .iter()
            .map(|name| Item {
                path: Path::new("here").join(name.trim_end_matches('/')),
                is_dir: name.ends_with('/'),
                changed: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_hours(36)),
            })
            .collect()
    }

    fn plan(rules: &Rules, names: &[&str], others: &[&str]) -> Vec<Planned> {
        let all = names
            .iter()
            .map(|n| n.trim_end_matches('/'))
            .chain(others.iter().copied());
        let taken = all.map(str::to_lowercase).collect();
        rules.plan(
            &items(names),
            &HashMap::from([(PathBuf::from("here"), taken)]),
        )
    }

    fn new(rules: &Rules, names: &[&str]) -> Vec<String> {
        plan(rules, names, &[]).into_iter().map(|p| p.new).collect()
    }

    #[test]
    fn no_rule_changes_nothing() {
        let planned = plan(&Rules::default(), &["a.txt", "b.v2/", ".env"], &[]);
        assert!(planned.iter().all(|p| p.old == p.new && !p.goes()));
    }

    #[test]
    fn names_are_made_by_the_rules_and_keep_their_extension() {
        let rules = Rules {
            find: "img_".into(),
            replace: "Foto ".into(),
            suffix: " (ok)".into(),
            ..Rules::default()
        };
        assert_eq!(
            new(&rules, &["IMG_1.JPG", "img_IMG_.png", "x.v1/"]),
            ["Foto 1 (ok).JPG", "Foto Foto  (ok).png", "x.v1 (ok)"]
        );
        let rules = Rules {
            name: "playa".into(),
            case: Case::Words,
            number: Number::After,
            start: 9,
            date: true,
            ..Rules::default()
        };
        assert_eq!(
            new(&rules, &["a.jpg", "b"]),
            ["1970-01-02 Playa 09.jpg", "1970-01-02 Playa 10"]
        );
    }

    #[test]
    fn letters_and_text_of_any_script() {
        assert_eq!(cased("el niño DON'T", Case::Words), "El Niño Don't");
        assert_eq!(replaced("Año AÑO año", "año", "x"), "x x x");
        assert_eq!(replaced("aab", "ab", "-"), "a-");
        assert_eq!(replaced("ab", "abc", "-"), "ab");
        // One letter that is two in lowercase.
        assert_eq!(replaced("İx", "x", "y"), "İy");
    }

    #[test]
    fn what_is_wrong_with_a_name_is_told() {
        let rules = Rules {
            name: "x".into(),
            ..Rules::default()
        };
        let problems = |rules: &Rules, names: &[&str], others: &[&str]| -> Vec<Option<Problem>> {
            let planned = plan(rules, names, others);
            planned.into_iter().map(|p| p.problem).collect()
        };
        let twice = Some(Problem::Twice);
        assert_eq!(
            problems(&rules, &["a.t", "b.T", "c"], &[]),
            [twice, twice, None]
        );
        assert_eq!(problems(&rules, &["a.t"], &["X.t"]), [Some(Problem::Taken)]);
        // Its own name in other letters is free.
        assert_eq!(problems(&rules, &["X.t"], &[]), [None]);
        let bad = Rules {
            suffix: "?".into(),
            ..Rules::default()
        };
        let bad = problems(&bad, &["a"], &[]);
        assert_eq!(bad, [Some(Problem::Name(NameError::BadChars))]);
    }

    /// An undo puts the items back in the order they went, so none may step where another was.
    #[test]
    fn the_name_another_item_has_now_is_taken() {
        let rules = Rules {
            name: "p".into(),
            number: Number::After,
            start: 2,
            ..Rules::default()
        };
        let planned = plan(&rules, &["p 01", "p 02"], &[]);
        assert_eq!(planned[0].problem, Some(Problem::Taken));
        assert_eq!(planned[1].problem, None);
    }
}
