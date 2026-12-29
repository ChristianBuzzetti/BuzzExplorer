// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Keeping Downloads tidy: the user's rules ([`arke_core::tidy`]), what they moved, and running
//! them, when asked to or by themselves every few minutes while that is on (off until the user
//! turns it on). Files are only moved, under a free name, never over another and never deleted;
//! each can be put back where it was. The page is `tidy_page.rs`.
//!
//! Kept across restarts in `tidy.json`, next to the settings.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use arke_core::Entry;
use arke_core::tidy::{Move, Rule, plan};
use gpui::{App, AppContext, Context, Entity, Global, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::explorer::Services;
use crate::json_store::{self, JsonFile, JsonStore, Parsed};
use crate::shell::{FileOp, Landing, OpProgress, Placed, PutBack, SettledOp, Undo};

/// A burst of typing becomes one write.
const SAVE_DELAY: Duration = Duration::from_millis(400);
const FILE_VERSION: u32 = 2;
/// A rule changed this recently may still be being written: they don't run by themselves yet.
const SETTLES: Duration = Duration::from_secs(45);
/// How often the rules run by themselves.
const EVERY: Duration = Duration::from_mins(2);
/// How many of the files moved are remembered.
const REMEMBERED: usize = 300;

/// A file the rules moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Moved {
    pub(crate) from: PathBuf,
    pub(crate) to: PathBuf,
    /// When, in seconds since 1970.
    pub(crate) at: u64,
    /// The rules ran by themselves.
    #[serde(default)]
    pub(crate) by_itself: bool,
}

/// What the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Tidy {
    version: u32,
    /// The folder kept tidy.
    pub(crate) folder: PathBuf,
    /// The rules run by themselves.
    pub(crate) auto: bool,
    pub(crate) rules: Vec<Rule>,
    /// The files moved, the last one first.
    pub(crate) moved: Vec<Moved>,
    /// Files put back, which the rules don't move by themselves again.
    kept: Vec<PathBuf>,
}

pub(crate) struct TidyStore {
    state: Tidy,
    /// Changed by the user before the file was read: theirs counts.
    touched: bool,
    /// When the user last changed something.
    changed: Option<Instant>,
    running: bool,
    services: Option<Services>,
    file: JsonFile<Tidy>,
    clock: Option<Task<()>>,
}

struct GlobalTidy(Entity<TidyStore>);

impl Global for GlobalTidy {}

/// `tidy.json`, next to the settings.
pub(crate) fn default_path() -> Option<PathBuf> {
    crate::paths::roaming_file("tidy.json")
}

impl JsonStore for TidyStore {
    const NAME: &'static str = "tidy";
    const SAVE_DELAY: Option<Duration> = Some(SAVE_DELAY);
    type Read = Tidy;
    type Written = Tidy;

    fn parse(mut file: Map<String, Value>) -> Parsed<Tidy> {
        // Of the first version, a kind with endings moved only the files that were both; now it
        // moves the ones that are either: not before the user saw that.
        let widened = file
            .get("rules")
            .and_then(Value::as_array)
            .is_some_and(|rules| {
                rules.iter().any(|rule| {
                    let text = |key| rule.get(key).and_then(Value::as_str);
                    text("what").is_some_and(|what| what != "any")
                        && text("words").is_some_and(|words| words.contains('.'))
                })
            });
        let rules: Parsed<Vec<Rule>> = json_store::entries(&mut file, "rules");
        let moved: Parsed<Vec<Moved>> = json_store::entries(&mut file, "moved");
        let kept: Parsed<Vec<PathBuf>> = json_store::entries(&mut file, "kept");
        let folder = file.get("folder").and_then(Value::as_str);
        Parsed {
            whole: rules.whole && moved.whole && kept.whole,
            value: Tidy {
                version: FILE_VERSION,
                folder: folder.map_or_else(PathBuf::new, PathBuf::from),
                // A rule that couldn't be read may have been the one that kept a file from
                // another: nothing runs by itself without it.
                auto: rules.whole
                    && !widened
                    && file.get("auto").and_then(Value::as_bool) == Some(true),
                rules: rules.value,
                moved: moved.value,
                kept: kept.value,
            },
        }
    }

    fn file(&mut self) -> &mut JsonFile<Tidy> {
        &mut self.file
    }

    fn to_write(&self) -> Tidy {
        Tidy {
            version: FILE_VERSION,
            ..self.state.clone()
        }
    }

    fn was_read(&mut self, read: Tidy, cx: &mut Context<Self>) {
        if self.touched {
            self.state.moved.extend(read.moved);
            self.state.kept.extend(read.kept);
        } else {
            self.state = read;
        }
        json_store::loaded(self, cx);
        self.mind_the_clock(cx);
    }
}

/// What a run did.
struct Ran {
    moved: Vec<(PathBuf, PathBuf)>,
    failed: usize,
}

/// The folder's files. Background thread.
pub(crate) fn listed(services: &Services, folder: &Path) -> Vec<Entry> {
    let entries = services.fs.read_dir(folder);
    entries.map_or_else(|_| Vec::new(), |all| all.flatten().collect())
}

/// Moves the files, folder by folder. Background thread.
fn run(services: &Services, moves: Vec<Move>) -> Ran {
    let mut by_folder: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for one in moves {
        by_folder.entry(one.to).or_default().push(one.from);
    }
    let mut ran = Ran {
        moved: Vec::new(),
        failed: 0,
    };
    for (dest, sources) in by_folder {
        let count = sources.len();
        let Some(mut taken) = room_in(services, &dest) else {
            ran.failed += count;
            continue;
        };
        let items = sources
            .iter()
            .map(|source| {
                let own = source.file_name().unwrap_or_default().to_string_lossy();
                let name = crate::remote_shell::free_name(&own, false, &taken);
                taken.insert(name.to_lowercase());
                Placed {
                    source: source.clone(),
                    folder: dest.clone(),
                    landing: if name == own {
                        Landing::Free
                    } else {
                        Landing::Renamed(name)
                    },
                }
            })
            .collect();
        let op = SettledOp {
            items,
            ..SettledOp::plain(FileOp::Move {
                sources,
                dest: dest.clone(),
            })
        };
        let progress = Arc::new(OpProgress::default());
        let (result, undo) = services.shell.file_op_settled(&op, None, &progress);
        if let Err(err) = result {
            log::info!("tidy: not all moved to {}: {err}", dest.display());
        }
        let done: Vec<_> = match undo {
            Some(Undo::PutBack(items)) => items
                .into_iter()
                .map(|item| (item.parent.join(item.name), PathBuf::from(item.now)))
                .collect(),
            _ => Vec::new(),
        };
        ran.failed += count.saturating_sub(done.len());
        ran.moved.extend(done);
    }
    ran
}

/// The names in `dest` (lowercase), which is made if only it is missing: a drive that isn't
/// there, or a folder whose own folder went, is no place to move anything. Background thread.
fn room_in(services: &Services, dest: &Path) -> Option<HashSet<String>> {
    if services.fs.stat(dest).is_err() {
        let (parent, name) = (dest.parent()?, dest.file_name()?);
        services.fs.stat(parent).ok()?;
        let op = FileOp::NewFolder {
            parent: parent.to_path_buf(),
            name: name.to_string_lossy().into_owned(),
        };
        if let Err(err) = services.shell.file_op(&op, None) {
            log::info!("tidy: {} can't be made: {err}", dest.display());
            return None;
        }
        return Some(HashSet::new());
    }
    let entries = services.fs.read_dir(dest).ok()?;
    Some(entries.flatten().map(|e| e.name.to_lowercase()).collect())
}

impl TidyStore {
    /// Creates the store and reads its file in the background. `None` keeps it in memory only
    /// (tests, benchmarks).
    pub(crate) fn init(
        path: Option<PathBuf>,
        services: Option<Services>,
        cx: &mut App,
    ) -> Entity<Self> {
        let store = cx.new(|_| Self {
            state: Tidy {
                version: FILE_VERSION,
                ..Tidy::default()
            },
            touched: false,
            changed: None,
            running: false,
            services,
            file: JsonFile::default(),
            clock: None,
        });
        cx.set_global(GlobalTidy(store.clone()));
        json_store::open(&store, path, cx);
        store
    }

    /// The app-wide store; in memory only if nothing set it up (GPUI tests).
    pub(crate) fn global(cx: &mut App) -> Entity<Self> {
        match cx.try_global::<GlobalTidy>() {
            Some(g) => g.0.clone(),
            None => Self::init(None, None, cx),
        }
    }

    pub(crate) const fn state(&self) -> &Tidy {
        &self.state
    }

    pub(crate) const fn is_running(&self) -> bool {
        self.running
    }

    /// Changes the rules, the folder or whether they run by themselves.
    pub(crate) fn change(&mut self, change: impl FnOnce(&mut Tidy), cx: &mut Context<Self>) {
        let before = self.state.clone();
        change(&mut self.state);
        if self.state != before {
            self.touched = true;
            self.changed = Some(cx.background_executor().now());
            json_store::changed(self, cx);
            self.mind_the_clock(cx);
            cx.notify();
        }
    }

    /// The folder to keep tidy. One that isn't the one the rules were turned on for is left alone
    /// until the user turns them on again.
    pub(crate) fn keep_tidy(&mut self, folder: &Path, cx: &mut Context<Self>) {
        self.change(
            |state| {
                if !arke_core::path::same(&state.folder, folder) {
                    state.auto = false;
                }
                state.folder = folder.to_path_buf();
            },
            cx,
        );
    }

    /// The page gives what it runs with to a store that has none (GPUI tests).
    pub(crate) fn serve(&mut self, services: &Services) {
        self.services.get_or_insert_with(|| services.clone());
    }

    /// Runs the rules every few minutes while that is on.
    fn mind_the_clock(&mut self, cx: &Context<Self>) {
        if !self.state.auto {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update(cx, Self::run_by_itself).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    fn run_by_itself(&mut self, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else {
            return;
        };
        let settling = self
            .changed
            .is_some_and(|at| cx.background_executor().now().duration_since(at) < SETTLES);
        if settling
            || self.running
            || !self.file.is_loaded()
            || self.state.folder.as_os_str().is_empty()
        {
            return;
        }
        let (folder, rules) = (self.state.folder.clone(), self.state.rules.clone());
        let kept: HashSet<PathBuf> = self.state.kept.iter().cloned().collect();
        self.start(
            true,
            move || {
                let entries = listed(&services, &folder);
                let mut moves = plan(&folder, &entries, &rules, SystemTime::now());
                moves.retain(|one| !kept.contains(&one.from));
                run(&services, moves)
            },
            cx,
        );
    }

    /// Moves the files of `moves` now.
    pub(crate) fn run_now(&mut self, moves: Vec<Move>, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else {
            return;
        };
        if !self.running && !moves.is_empty() {
            self.start(false, move || run(&services, moves), cx);
        }
    }

    fn start(
        &mut self,
        by_itself: bool,
        work: impl FnOnce() -> Ran + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.running = true;
        let ran = crate::ask::on_thread("tidy", work);
        cx.spawn(async move |this, cx| {
            let ran = ran.await;
            let _ = this.update(cx, |store, cx| {
                store.running = false;
                if let Some(ran) = ran {
                    store.note(ran, by_itself, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn note(&mut self, ran: Ran, by_itself: bool, cx: &mut Context<Self>) {
        if ran.failed > 0 {
            log::info!("tidy: {} files stay", ran.failed);
        }
        if ran.moved.is_empty() {
            return;
        }
        let at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let moved = ran.moved.into_iter().map(|(from, to)| Moved {
            from,
            to,
            at,
            by_itself,
        });
        self.state.moved.splice(0..0, moved);
        self.state.moved.truncate(REMEMBERED);
        json_store::changed(self, cx);
    }

    /// Puts `moved` back where it was, unless something else has its name there now.
    pub(crate) fn put_back(&mut self, moved: Moved, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else {
            return;
        };
        if self.running {
            return;
        }
        self.running = true;
        let one = moved.clone();
        let done = crate::ask::on_thread("tidy-back", move || {
            let (parent, name) = arke_core::path::folder_and_name(&one.from)?;
            if services.fs.stat(&one.from).is_ok() {
                return None;
            }
            let undo = Undo::PutBack(vec![PutBack {
                now: one.to.to_string_lossy().into_owned(),
                parent,
                name,
            }]);
            services.shell.undo(&undo, None).ok()
        });
        cx.spawn(async move |this, cx| {
            let done = done.await.flatten().is_some();
            let _ = this.update(cx, |store, cx| {
                store.running = false;
                if done {
                    store.state.moved.retain(|m| *m != moved);
                    store.state.kept.retain(|path| *path != moved.from);
                    store.state.kept.insert(0, moved.from.clone());
                    store.state.kept.truncate(REMEMBERED);
                    json_store::changed(store, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
