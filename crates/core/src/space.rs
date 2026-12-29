// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Where the space of a drive or folder goes: every folder below with its total, the biggest
//! files, and the big ones that have not changed in a long time.
//!
//! Only lists folders, as [`crate::dirsize`] does: no file is opened, links are not followed and
//! cloud files that are not on this device count as what they take here, nothing. Files the system
//! or a program needs are told apart ([`Found::kept`]), so that cleaning up never offers them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use crate::dirsize::{CATEGORY_COUNT, Category, on_disk_in};
use crate::entry::EntryKind;
use crate::fs::Fs;

/// Files each list of a [`Report`] holds at most, the biggest ones.
pub const LISTED: usize = 1000;

/// Files smaller than this are never listed as unused: there are too many to look through, and
/// they free next to nothing.
const OLD_MIN: u64 = 1024 * 1024;

/// Threads listing folders at once, as many as [`crate::dirsize::usage`] uses.
const WALKERS: usize = 4;

/// `FILE_ATTRIBUTE_SYSTEM`.
const ATTR_SYSTEM: u32 = 0x4;

/// A file, or a folder with all that is in it, worth a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Where it is.
    pub path: PathBuf,
    /// What it takes on disk.
    pub bytes: u64,
    /// When it (or anything in it) last changed.
    pub changed: Option<SystemTime>,
    /// A folder.
    pub is_dir: bool,
    /// It belongs to a program ([`is_program_data`]): shown, but not offered for removal.
    pub kept: bool,
}

/// A folder of a [`Report`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Its name; for the first one, the whole path.
    name: Box<str>,
    /// The folder it is in, by its place in the report; the first one is in itself.
    parent: u32,
    /// What everything in it takes on disk.
    pub bytes: u64,
    /// What the files directly in it take.
    pub loose: u64,
    /// Files in it, recursively.
    pub files: u64,
    /// When something in it last changed.
    pub changed: Option<SystemTime>,
    /// Something in it could not be read, so the numbers are an undercount.
    pub partial: bool,
}

/// What [`scan`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Every folder; the one scanned first, and each after the one it is in.
    folders: Vec<Folder>,
    /// What each [`Category`] takes, in [`Category::ALL`] order.
    pub categories: [u64; CATEGORY_COUNT],
    /// The biggest files, biggest first, without the system's.
    pub largest: Vec<Found>,
    /// The biggest files not changed since the date asked for, biggest first, without the
    /// system's and programs' own.
    pub old: Vec<Found>,
}

impl Report {
    /// The folder at `ix`; 0 is the one scanned.
    pub fn folder(&self, ix: usize) -> Option<&Folder> {
        self.folders.get(ix)
    }

    /// The whole path of the folder at `ix`.
    pub fn path(&self, ix: usize) -> PathBuf {
        let mut names = Vec::new();
        let mut at = ix;
        while at != 0 {
            names.push(&*self.folders[at].name);
            at = self.folders[at].parent as usize;
        }
        let mut path = PathBuf::from(self.folders.first().map_or("", |f| &*f.name));
        path.extend(names.into_iter().rev());
        path
    }

    /// The name of the folder at `ix`.
    pub fn name(&self, ix: usize) -> &str {
        &self.folders[ix].name
    }

    /// The folder the one at `ix` is in; `None` for the one scanned.
    pub fn parent(&self, ix: usize) -> Option<usize> {
        (ix != 0).then(|| self.folders[ix].parent as usize)
    }

    /// The folders directly in the one at `ix` that take something, biggest first. Looks through
    /// every folder: for when one is opened, not for each frame.
    pub fn children(&self, ix: usize) -> Vec<usize> {
        let mut found: Vec<usize> = (1..self.folders.len())
            .filter(|&i| self.folders[i].parent as usize == ix && self.folders[i].bytes > 0)
            .collect();
        found.sort_by_key(|&i| Reverse(self.folders[i].bytes));
        found
    }

    /// The folders in the one at `ix`, in those and so on, `levels` deep: those directly in each
    /// that take something, biggest first. One look through every folder, as [`Self::children`].
    pub fn below(&self, ix: usize, levels: u8) -> HashMap<usize, Vec<usize>> {
        let mut found: HashMap<usize, Vec<usize>> = HashMap::new();
        // How many more levels are wanted in each; a folder comes after the one it is in.
        let mut left = HashMap::from([(ix, levels)]);
        for (at, folder) in self.folders.iter().enumerate().skip(1) {
            let parent = folder.parent as usize;
            let Some(more) = left.get(&parent).copied().filter(|more| *more > 0) else {
                continue;
            };
            if folder.bytes > 0 {
                left.insert(at, more - 1);
                found.entry(parent).or_default().push(at);
            }
        }
        for folders in found.values_mut() {
            folders.sort_by_key(|&at| Reverse(self.folders[at].bytes));
        }
        found
    }

    /// `found` is gone: it leaves the lists, and the folders it was in take that much less.
    pub fn forget(&mut self, found: &Found) {
        self.largest.retain(|f| f.path != found.path);
        self.old.retain(|f| f.path != found.path);
        let root = self.path(0);
        let Ok(rest) = found.path.strip_prefix(&root) else {
            return;
        };
        let mut at = 0;
        let mut chain = vec![0];
        for part in rest.components() {
            let name = part.as_os_str().to_string_lossy();
            let next = (1..self.folders.len()).find(|&ix| {
                self.folders[ix].parent as usize == at && *self.folders[ix].name == *name
            });
            let Some(next) = next else {
                break;
            };
            at = next;
            chain.push(at);
        }
        for &ix in &chain {
            let folder = &mut self.folders[ix];
            folder.bytes = folder.bytes.saturating_sub(found.bytes);
        }
        if !found.is_dir {
            let folder = &mut self.folders[at];
            folder.loose = folder.loose.saturating_sub(found.bytes);
            let ext = found.path.extension().unwrap_or_default();
            let kind = Category::of_extension(&ext.to_string_lossy().to_lowercase());
            let sum = &mut self.categories[kind.index()];
            *sum = sum.saturating_sub(found.bytes);
        }
    }

    /// In a sketch: `found`, listed in the folder `near` tells, counts there and in those above.
    fn count(&mut self, near: Near, found: &Folder) {
        let mut at = near.at as usize;
        if near.depth <= SKETCHED {
            self.folders[at].loose += found.loose;
        }
        loop {
            let folder = &mut self.folders[at];
            folder.bytes += found.bytes;
            folder.files += found.files;
            folder.changed = folder.changed.max(found.changed);
            if at == 0 {
                return;
            }
            at = folder.parent as usize;
        }
    }

    /// In a sketch: where the folder `name` in the one `near` tells is, added unless it is too
    /// deep.
    fn draw(&mut self, near: Near, name: &str) -> Near {
        let depth = near.depth.saturating_add(1).min(SKETCHED + 1);
        let at = match u32::try_from(self.folders.len()) {
            Ok(at) if depth <= SKETCHED => {
                self.folders.push(folder(name, near.at));
                at
            }
            _ => near.at,
        };
        Near { at, depth }
    }

    /// Adds each folder's numbers to the one it is in: a folder comes after its parent, so going
    /// backwards each is complete when its turn comes.
    fn add_up(&mut self) {
        for ix in (1..self.folders.len()).rev() {
            let folder = &self.folders[ix];
            let (at, bytes, files) = (folder.parent as usize, folder.bytes, folder.files);
            let (changed, partial) = (folder.changed, folder.partial);
            let parent = &mut self.folders[at];
            parent.bytes += bytes;
            parent.files += files;
            parent.changed = parent.changed.max(changed);
            parent.partial |= partial;
        }
    }
}

/// What a [`scan`] has counted so far, read by whoever shows it.
#[derive(Debug, Default)]
pub struct Progress {
    /// Files seen.
    pub files: AtomicU64,
    /// What they take on disk.
    pub bytes: AtomicU64,
    /// The folders down to [`SKETCHED`], with what was counted in each until now.
    sketch: parking_lot::Mutex<Report>,
}

impl Progress {
    /// The place scanned as far as it is known: only its first folders, their numbers growing.
    pub fn so_far(&self) -> Report {
        self.sketch.lock().clone()
    }
}

/// How many folders deep [`Progress::so_far`] goes.
const SKETCHED: u8 = 3;

/// Where a folder is in the sketch.
#[derive(Clone, Copy, Default)]
struct Near {
    /// Its place there, or that of the last one above it that has one.
    at: u32,
    /// How deep the folder itself is, [`SKETCHED`] + 1 for all below that.
    depth: u8,
}

/// Whether `path` is in a folder of the system's or of installed programs, at the top of a drive.
pub fn is_system_place(path: &Path) -> bool {
    const PLACES: &[&str] = if cfg!(windows) {
        &[
            "$recycle.bin",
            "$windows.~bt",
            "$windows.~ws",
            "$winreagent",
            "boot",
            "config.msi",
            "msocache",
            "perflogs",
            "program files",
            "program files (x86)",
            "programdata",
            "recovery",
            "system volume information",
            "windows",
            "windowsapps",
        ]
    } else {
        &[
            "bin", "boot", "dev", "etc", "lib", "lib64", "opt", "proc", "root", "run", "sbin",
            "snap", "sys", "usr", "var",
        ]
    };
    path.components()
        .find_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .is_some_and(|top| PLACES.contains(&top.as_str()))
}

/// Whether `path` is where programs keep what is theirs in the user's folder: removing a file
/// there can break the program.
pub fn is_program_data(path: &Path) -> bool {
    path.components().any(|part| {
        let Component::Normal(name) = part else {
            return false;
        };
        if cfg!(windows) {
            name.eq_ignore_ascii_case("AppData")
        } else {
            [".config", ".local", ".cache", ".var"]
                .iter()
                .any(|dir| name == *dir)
        }
    })
}

/// The biggest files seen, [`LISTED`] at most.
#[derive(Default)]
struct Top(BinaryHeap<Reverse<(u64, PathBuf, Option<SystemTime>)>>);

impl Top {
    /// The size a file must be over to get in.
    fn floor(&self) -> u64 {
        if self.0.len() < LISTED {
            0
        } else {
            self.0.peek().map_or(0, |Reverse((bytes, ..))| *bytes)
        }
    }

    fn add(&mut self, bytes: u64, path: PathBuf, changed: Option<SystemTime>) {
        if bytes > self.floor() {
            self.0.push(Reverse((bytes, path, changed)));
            if self.0.len() > LISTED {
                self.0.pop();
            }
        }
    }

    fn into_found(self) -> Vec<Found> {
        let mut all: Vec<Found> = self
            .0
            .into_iter()
            .map(|Reverse((bytes, path, changed))| Found {
                kept: is_program_data(&path),
                path,
                bytes,
                changed,
                is_dir: false,
            })
            .collect();
        all.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        all
    }
}

/// What the walkers share.
struct Shared {
    /// Folders still to list, with their place in the report.
    todo: Vec<(PathBuf, u32)>,
    /// Folders being listed right now.
    busy: usize,
    report: Report,
    /// Each folder of the report in the sketch.
    near: Vec<Near>,
    largest: Top,
    old: Top,
}

/// Where a scan is, for its walkers.
struct Walk<'a> {
    fs: &'a dyn Fs,
    cluster: u64,
    old_before: SystemTime,
    cancel: &'a AtomicBool,
    progress: &'a Progress,
    shared: parking_lot::Mutex<Shared>,
    /// More folders to list, or the walk is over.
    work: parking_lot::Condvar,
}

/// The folder a walker is listing: no longer busy, and unread, when the listing panics (a file
/// system driver's bug), so the others don't wait for it forever.
struct Listing<'a, 'b> {
    walk: &'a Walk<'b>,
    ix: u32,
    done: bool,
}

impl Drop for Listing<'_, '_> {
    fn drop(&mut self) {
        if !self.done {
            let mut shared = self.walk.shared.lock();
            shared.busy -= 1;
            shared.report.folders[self.ix as usize].partial = true;
            drop(shared);
            self.walk.work.notify_all();
        }
    }
}

/// Goes through everything below `root` and says where its space goes. `cluster` is the drive's
/// allocation unit (0 when unknown); files not changed since `old_before` go to [`Report::old`].
/// `None` when cancelled. Background thread.
pub fn scan(
    fs: &dyn Fs,
    root: &Path,
    cluster: u64,
    old_before: SystemTime,
    cancel: &AtomicBool,
    progress: &Progress,
) -> Option<Report> {
    crate::fs::debug_assert_not_ui_thread("space::scan", root);
    let whole = folder(&root.to_string_lossy(), 0);
    progress.sketch.lock().folders = vec![whole.clone()];
    let walk = Walk {
        fs,
        cluster,
        old_before,
        cancel,
        progress,
        shared: parking_lot::Mutex::new(Shared {
            todo: vec![(root.to_path_buf(), 0)],
            busy: 0,
            report: Report {
                folders: vec![whole],
                ..Report::default()
            },
            near: vec![Near::default()],
            largest: Top::default(),
            old: Top::default(),
        }),
        work: parking_lot::Condvar::new(),
    };
    std::thread::scope(|scope| {
        let walkers: Vec<_> = (0..WALKERS)
            .map(|_| scope.spawn(|| walker(&walk)))
            .collect();
        for walker in walkers {
            if walker.join().is_err() {
                log::warn!("a space walker panicked");
            }
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let shared = walk.shared.into_inner();
    let mut report = shared.report;
    // Left only when every walker panicked.
    if !shared.todo.is_empty() {
        report.folders[0].partial = true;
    }
    report.add_up();
    report.largest = shared.largest.into_found();
    report.old = shared.old.into_found();
    Some(report)
}

fn folder(name: &str, parent: u32) -> Folder {
    Folder {
        name: name.into(),
        parent,
        bytes: 0,
        loose: 0,
        files: 0,
        changed: None,
        partial: false,
    }
}

/// What one folder holds directly.
struct Listed {
    folder: Folder,
    dirs: Vec<String>,
    categories: [u64; CATEGORY_COUNT],
    /// Files that may be among the biggest, and among the biggest old ones.
    big: Vec<(u64, PathBuf, Option<SystemTime>)>,
    old: Vec<(u64, PathBuf, Option<SystemTime>)>,
}

/// Lists `dir`; only files over the `floors` of the two lists are named.
fn list(walk: &Walk<'_>, dir: &Path, floors: (u64, u64)) -> Listed {
    let mut found = Listed {
        folder: folder("", 0),
        dirs: Vec::new(),
        categories: [0; CATEGORY_COUNT],
        big: Vec::new(),
        old: Vec::new(),
    };
    let Ok(entries) = walk.fs.read_dir(dir) else {
        found.folder.partial = true;
        return found;
    };
    let system = is_system_place(dir);
    let program = is_program_data(dir);
    for entry in entries {
        let Ok(entry) = entry else {
            found.folder.partial = true;
            continue;
        };
        match entry.kind {
            EntryKind::Dir => found.dirs.push(entry.name.to_string()),
            EntryKind::File => {
                let bytes = on_disk_in(&entry, dir, walk.cluster);
                // A file copied here keeps the date it was changed, so the copy's own counts too.
                let changed = entry.modified.max(entry.created);
                found.folder.files += 1;
                found.folder.loose += bytes;
                found.folder.changed = found.folder.changed.max(changed);
                found.categories[Category::of(&entry).index()] += bytes;
                if system || entry.attributes & ATTR_SYSTEM != 0 {
                    continue;
                }
                let is_old =
                    !program && bytes >= OLD_MIN && changed.is_some_and(|at| at < walk.old_before);
                if bytes > floors.0 {
                    found.big.push((bytes, dir.join(&*entry.name), changed));
                }
                if is_old && bytes > floors.1 {
                    found.old.push((bytes, dir.join(&*entry.name), changed));
                }
            }
            EntryKind::Link { .. } => {}
        }
    }
    found.folder.bytes = found.folder.loose;
    found
}

/// One thread: lists folders until there are none left, and none being listed that could add
/// more.
fn walker(walk: &Walk<'_>) {
    let mut shared = walk.shared.lock();
    loop {
        if walk.cancel.load(Ordering::Relaxed) {
            drop(shared);
            walk.work.notify_all();
            return;
        }
        let Some((dir, ix)) = shared.todo.pop() else {
            if shared.busy == 0 {
                drop(shared);
                walk.work.notify_all();
                return;
            }
            walk.work.wait(&mut shared);
            continue;
        };
        shared.busy += 1;
        let floors = (shared.largest.floor(), shared.old.floor());
        drop(shared);
        let mut listing = Listing {
            walk,
            ix,
            done: false,
        };
        let found = list(walk, &dir, floors);
        walk.progress
            .files
            .fetch_add(found.folder.files, Ordering::Relaxed);
        walk.progress
            .bytes
            .fetch_add(found.folder.bytes, Ordering::Relaxed);
        shared = walk.shared.lock();
        for (sum, bytes) in shared.report.categories.iter_mut().zip(found.categories) {
            *sum += bytes;
        }
        for (bytes, path, changed) in found.big {
            shared.largest.add(bytes, path, changed);
        }
        for (bytes, path, changed) in found.old {
            shared.old.add(bytes, path, changed);
        }
        let mut more = false;
        let near = shared.near[ix as usize];
        let mut sketch = walk.progress.sketch.lock();
        sketch.count(near, &found.folder);
        for name in found.dirs {
            let Ok(at) = u32::try_from(shared.report.folders.len()) else {
                break;
            };
            shared.report.folders.push(folder(&name, ix));
            shared.near.push(sketch.draw(near, &name));
            shared.todo.push((dir.join(name), at));
            more = true;
        }
        drop(sketch);
        let here = &mut shared.report.folders[ix as usize];
        here.bytes = found.folder.bytes;
        here.loose = found.folder.loose;
        here.files = found.folder.files;
        here.changed = found.folder.changed;
        here.partial = found.folder.partial;
        shared.busy -= 1;
        listing.done = true;
        if more || shared.busy == 0 {
            walk.work.notify_all();
        }
    }
}

/// What lies in the folder for temporary files `dir` that nothing changed since `before`: its
/// files, and its folders whole, biggest first. A folder that could not be read through is left
/// out, as something in it may be in use. `None` when cancelled. Background thread.
pub fn temporary(
    fs: &dyn Fs,
    dir: &Path,
    cluster: u64,
    before: SystemTime,
    cancel: &AtomicBool,
) -> Option<Vec<Found>> {
    let unused = |changed: Option<SystemTime>| changed.is_some_and(|at| at < before);
    let report = scan(
        fs,
        dir,
        cluster,
        SystemTime::UNIX_EPOCH,
        cancel,
        &Progress::default(),
    )?;
    let mut found: Vec<Found> = report
        .children(0)
        .into_iter()
        .filter(|&ix| !report.folders[ix].partial && unused(report.folders[ix].changed))
        .map(|ix| Found {
            path: report.path(ix),
            bytes: report.folders[ix].bytes,
            changed: report.folders[ix].changed,
            is_dir: true,
            kept: false,
        })
        .collect();
    let files = fs.read_dir(dir).into_iter().flatten().flatten();
    found.extend(files.filter_map(|entry| {
        let changed = entry.modified.max(entry.created);
        let bytes = on_disk_in(&entry, dir, cluster);
        (matches!(entry.kind, EntryKind::File) && bytes > 0 && unused(changed)).then(|| Found {
            path: dir.join(&*entry.name),
            bytes,
            changed,
            is_dir: false,
            kept: false,
        })
    }));
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    Some(found)
}
