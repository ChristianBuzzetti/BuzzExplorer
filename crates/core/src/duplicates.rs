// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Files that are the same, byte for byte, wherever they are below a folder.
//!
//! Only files of the same size are read: first their start, and those that agree in it whole.
//! What programs keep for themselves is left out ([`is_kept_by_a_program`]), since a second copy
//! there is there for a reason, and so are files in the cloud, which reading would download.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sha2::{Digest as _, Sha256};

use crate::entry::{Entry, EntryKind};
use crate::fs::Fs;
use crate::space::{Found, is_program_data, is_system_place};

/// Smaller files are left out: many, and they free next to nothing.
pub const LEAST: u64 = 100 * 1024;
/// How much of a file is read to tell it apart from others of its size.
const HEAD: u64 = 16 * 1024;
/// How much is read at once.
const BLOCK: usize = 1024 * 1024;
/// `FILE_ATTRIBUTE_HIDDEN` and `FILE_ATTRIBUTE_SYSTEM`.
const ATTR_HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;

/// How far [`find`] is.
#[derive(Debug, Default)]
pub struct Progress {
    /// Files seen.
    pub files: AtomicU64,
    /// Bytes read of those to compare.
    pub read: AtomicU64,
    /// Bytes to read at most; 0 while files are still being looked for.
    pub total: AtomicU64,
}

/// Whether the folder `name` holds what belongs together, copies and all: a hidden folder
/// (`.git`), or the parts a project is built from.
fn is_kept_together(entry: &Entry) -> bool {
    entry.name.starts_with('.')
        || entry.attributes & ATTR_HIDDEN_OR_SYSTEM != 0
        || matches!(
            &*entry.name.to_lowercase(),
            "node_modules" | "site-packages" | "__pycache__" | "venv"
        )
}

/// Whether the folder with `entries` is one whole thing that needs each of its files where it is: a
/// project, a program with its uninstaller, a browser's profile or an unpacked Oracle installer.
fn is_one_thing(entries: &[Entry]) -> bool {
    entries.iter().any(|entry| {
        let name = entry.name.to_lowercase();
        if matches!(entry.kind, EntryKind::Dir) {
            matches!(&*name, ".git" | ".svn" | ".hg" | "node_modules" | "opatch")
        } else {
            matches!(
                &*name,
                "package.json"
                    | "cargo.toml"
                    | "go.mod"
                    | "pyproject.toml"
                    | "pom.xml"
                    | "pyvenv.cfg"
                    | "local state"
                    | "unins000.exe"
            )
        }
    })
}

/// Whether `path` is where Go keeps the modules it downloaded.
fn is_module_cache(path: &Path) -> bool {
    path.ends_with("go/pkg")
}

/// Whether a program needs the file where it is, whatever else is the same.
fn is_kept_by_a_program(entry: &Entry) -> bool {
    entry.attributes & ATTR_HIDDEN_OR_SYSTEM != 0
        || matches!(
            entry.extension(),
            "dll" | "sys" | "pyd" | "so" | "lib" | "node" | "ocx" | "mui"
        )
}

fn found(path: PathBuf, entry: &Entry) -> Found {
    Found {
        path,
        bytes: entry.size,
        changed: entry.modified,
        is_dir: false,
        kept: false,
    }
}

/// The files below `root` that have others the same as them, each group with the one to keep
/// first: the oldest, and of those the one with the shortest path. The group that frees most
/// comes first. `None` when cancelled. Background thread.
pub fn find(
    fs: &dyn Fs,
    root: &Path,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Option<Vec<Vec<Found>>> {
    crate::fs::debug_assert_not_ui_thread("duplicates::find", root);
    let mut sizes: HashMap<u64, Vec<Found>> = HashMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(entries) = fs.read_dir(&dir) else {
            continue;
        };
        let entries: Vec<Entry> = entries.flatten().collect();
        // The folder asked for is looked through whatever it is.
        if dir != root && is_one_thing(&entries) {
            continue;
        }
        for entry in entries {
            let path = dir.join(&*entry.name);
            match entry.kind {
                EntryKind::Dir => {
                    if !is_kept_together(&entry)
                        && !is_system_place(&path)
                        && !is_program_data(&path)
                        && !is_module_cache(&path)
                    {
                        todo.push(path);
                    }
                }
                EntryKind::File => {
                    progress.files.fetch_add(1, Ordering::Relaxed);
                    if entry.size >= LEAST
                        && !entry.is_cloud_placeholder()
                        && !is_kept_by_a_program(&entry)
                    {
                        sizes
                            .entry(entry.size)
                            .or_default()
                            .push(found(path, &entry));
                    }
                }
                EntryKind::Link { .. } => {}
            }
        }
    }
    sizes.retain(|_, files| files.len() > 1);
    let total = sizes
        .iter()
        .map(|(size, files)| size * files.len() as u64)
        .sum();
    progress.total.store(total, Ordering::Relaxed);

    let mut groups = Vec::new();
    for (size, files) in sizes {
        // By their start, then those that agree in it by all of them.
        let mut heads: HashMap<Vec<u8>, Vec<Found>> = HashMap::new();
        for file in files {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            match fs.read_head(&file.path, HEAD) {
                Ok(head) => heads.entry(head).or_default().push(file),
                Err(_) => skip(progress, size),
            }
        }
        for alike in heads.into_values() {
            if alike.len() < 2 {
                skip(progress, size);
                continue;
            }
            let mut whole: HashMap<[u8; 32], Vec<Found>> = HashMap::new();
            for file in alike {
                if let Some(sum) = checksum(fs, &file, cancel, progress) {
                    whole.entry(sum).or_default().push(file);
                } else if cancel.load(Ordering::Relaxed) {
                    return None;
                }
            }
            groups.extend(whole.into_values().filter(|files| files.len() > 1));
        }
    }
    for group in &mut groups {
        group.sort_by(|a, b| {
            let length = |f: &Found| f.path.as_os_str().len();
            (a.changed.cmp(&b.changed))
                .then_with(|| length(a).cmp(&length(b)))
                .then_with(|| a.path.cmp(&b.path))
        });
    }
    groups.sort_by(|a, b| {
        spare(b)
            .cmp(&spare(a))
            .then_with(|| a[0].path.cmp(&b[0].path))
    });
    Some(groups)
}

/// What removing all but one of `group` frees.
pub fn spare(group: &[Found]) -> u64 {
    group.iter().skip(1).map(|f| f.bytes).sum()
}

fn skip(progress: &Progress, size: u64) {
    progress.read.fetch_add(size, Ordering::Relaxed);
}

/// The checksum of the whole file; `None` if it can't be read, isn't as long as it was listed, or
/// `cancel` is set.
fn checksum(
    fs: &dyn Fs,
    file: &Found,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Option<[u8; 32]> {
    let mut from = fs.open_sequential(&file.path).ok()?;
    let mut block = vec![0; BLOCK];
    let mut sum = Sha256::new();
    let mut length = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let count = match from.read(&mut block) {
            Ok(0) => break,
            Ok(count) => count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        sum.update(&block[..count]);
        length += count as u64;
        progress.read.fetch_add(count as u64, Ordering::Relaxed);
    }
    (length == file.bytes).then(|| sum.finalize().into())
}

/// Of the files `going` from `group`, those that still may go: each is as it was when it was
/// compared, and so is another of the group that stays. Looked at again right before, as minutes
/// may have passed. Background thread.
pub fn still_spare(fs: &dyn Fs, group: &[Found], going: &[PathBuf]) -> Vec<PathBuf> {
    let same = |file: &Found| {
        fs.stat(&file.path)
            .is_ok_and(|now| now.size == file.bytes && now.modified == file.changed)
    };
    let stays = |file: &&Found| !going.contains(&file.path);
    if !group.iter().filter(stays).any(same) {
        return Vec::new();
    }
    group
        .iter()
        .filter(|file| going.contains(&file.path) && same(file))
        .map(|file| file.path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeFs;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    const ROOT: &str = if cfg!(windows) { r"D:\stuff" } else { "/stuff" };

    fn file(name: &str, size: usize, day: u64) -> Entry {
        let at = SystemTime::UNIX_EPOCH + Duration::from_hours(24 * day);
        Entry::new(name, EntryKind::File, size as u64, Some(at), 0)
    }

    fn dir(name: &str) -> Entry {
        Entry::new(name, EntryKind::Dir, 0, None, 0)
    }

    fn bytes(fill: u8, last: u8) -> Vec<u8> {
        let mut all = vec![fill; 200 * 1024];
        *all.last_mut().unwrap() = last;
        all
    }

    /// `a` and its copies in two folders; `near` differs from them in its last byte only.
    fn stuff() -> Arc<FakeFs> {
        let (fs, root) = (FakeFs::new(), Path::new(ROOT));
        let size = 200 * 1024;
        let mut hidden = file("h.bin", size, 1);
        hidden.attributes = 0x2;
        fs.insert_dir(
            root,
            vec![
                dir("in"),
                dir("node_modules"),
                file("new copy.bin", size, 9),
                file("near.bin", size, 1),
                file("small.txt", 10, 1),
                file("x.dll", size, 1),
                hidden,
            ],
        );
        fs.insert_dir(root.join("in"), vec![file("a.bin", size, 2)]);
        fs.insert_dir(root.join("node_modules"), vec![file("a.bin", size, 1)]);
        for name in [
            "new copy.bin",
            "x.dll",
            "h.bin",
            "in/a.bin",
            "node_modules/a.bin",
        ] {
            let path: PathBuf = root.join(name.split('/').collect::<PathBuf>());
            fs.set_content(path, bytes(7, 7));
        }
        fs.set_content(root.join("near.bin"), bytes(7, 8));
        fs
    }

    fn look(fs: &FakeFs) -> Vec<Vec<Found>> {
        find(
            fs,
            Path::new(ROOT),
            &AtomicBool::new(false),
            &Progress::default(),
        )
        .unwrap()
    }

    #[test]
    fn only_whole_copies_outside_programs_are_the_same_and_the_oldest_stays() {
        let groups = look(&stuff());
        assert_eq!(groups.len(), 1);
        let root = Path::new(ROOT);
        let paths: Vec<_> = groups[0].iter().map(|f| f.path.clone()).collect();
        assert_eq!(
            paths,
            [root.join("in").join("a.bin"), root.join("new copy.bin")]
        );
        assert_eq!(spare(&groups[0]), 200 * 1024);
    }

    /// A program's folder needs its files, whatever else is the same; the folder asked for is gone
    /// through even if it is one.
    #[test]
    fn what_belongs_to_a_program_is_left_out() {
        let (fs, root) = (stuff(), Path::new(ROOT));
        let size = 200 * 1024;
        fs.insert_dir(
            root.join("in"),
            vec![file("a.bin", size, 2), file("go.mod", 9, 1)],
        );
        assert!(look(&fs).is_empty());
        let groups = find(
            &*fs,
            &root.join("in"),
            &AtomicBool::new(false),
            &Progress::default(),
        );
        assert!(groups.unwrap().is_empty());
        assert!(is_one_thing(&[dir("OPatch")]) && !is_one_thing(&[file("OPatch", 1, 1)]));
        assert!(is_module_cache(
            Path::new("x").join("go").join("pkg").as_path()
        ));
    }

    #[test]
    fn it_ends_when_cancelled() {
        let cancel = AtomicBool::new(true);
        assert!(find(&*stuff(), Path::new(ROOT), &cancel, &Progress::default()).is_none());
    }

    /// Nothing goes once the one that was to stay has changed or is gone.
    #[test]
    fn a_copy_goes_only_while_another_stays_as_it_was() {
        let fs = stuff();
        let group = look(&fs).remove(0);
        let going = vec![group[1].path.clone()];
        assert_eq!(still_spare(&*fs, &group, &going), going);
        let all: Vec<_> = group.iter().map(|f| f.path.clone()).collect();
        assert!(still_spare(&*fs, &group, &all).is_empty());
        fs.remove(&Path::new(ROOT).join("in"), "a.bin");
        assert!(still_spare(&*fs, &group, &going).is_empty());
    }
}
