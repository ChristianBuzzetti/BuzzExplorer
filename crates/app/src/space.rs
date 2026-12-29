// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Space page: what takes up a drive or folder, and what could go. It scans only when asked
//! to ([`arke_core::space`]), opens files only to tell which are the same
//! ([`arke_core::duplicates`]), and what is picked in it goes to the Recycle Bin the way the
//! Delete key sends it, never for good. Opening, closing and the title row are in
//! `workspace/space_page.rs`.

mod map;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use arke_core::dirsize::Category;
use arke_core::duplicates;
use arke_core::entry::{Entry, EntryKind};
use arke_core::format::{format_count, format_size};
use arke_core::space::{self, Found, Progress, Report};
use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, Pixels, Render,
    ScrollHandle, SharedString, Size, UniformListScrollHandle, Window, canvas, div, prelude::*, px,
    relative, svg,
};

use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::components::{
    Button, ButtonVariant, CheckState, IconButton, Segmented, check_box, segment,
};
use crate::explorer::{Services, entry_icon, item_list, scrolled};
use crate::keynav::KeyStop as _;
use crate::properties::{category_color, category_name};
use crate::scrollbar::ScrollbarDrag;
use crate::settings::SettingsStore;
use crate::theme;

const DAY: Duration = Duration::from_hours(24);
/// How long ago a file was last used to be listed as unused, in months: the choices.
const MONTHS: [u32; 3] = [3, 6, 12];
/// Temporary items changed since are left out: a program may still be using them.
const TEMP_AGE: Duration = Duration::from_hours(2 * 24);
/// How often what is on its way to the Recycle Bin is looked for, and for how long.
const GONE_EVERY: Duration = Duration::from_millis(700);
/// Turns without any of them gone, after which the rest is taken to stay.
const GONE_TURNS: usize = 130;

/// How many folders deep the map goes.
const MAP_LEVELS: u8 = 3;
/// The files the map shows at most, the biggest ones.
const MAP_FILES: usize = 150;
/// A block smaller than this, in square pixels, can't be told from its neighbors.
const MAP_LEAST: f32 = 90.;

const fn months(count: u32) -> Duration {
    DAY.saturating_mul(count * 30)
}

/// What the page asks of the window.
pub(crate) enum SpaceEvent {
    Close,
    /// Show this item selected in its folder, in a tab.
    Show(PathBuf),
    /// Open this folder in a tab.
    Open(PathBuf),
    /// Send these to the Recycle Bin.
    Recycle(Vec<PathBuf>),
    OpenBin,
}

/// A place the page offers to look at.
#[derive(Clone)]
pub(crate) struct Place {
    pub(crate) label: String,
    pub(crate) path: PathBuf,
    pub(crate) icon: Icon,
    /// (free, total) bytes of a drive.
    pub(crate) space: Option<(u64, u64)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Folders,
    Large,
    Old,
    Duplicates,
    Temporary,
}

impl Tab {
    const ALL: [Self; 5] = [
        Self::Folders,
        Self::Large,
        Self::Old,
        Self::Duplicates,
        Self::Temporary,
    ];

    fn label(self) -> String {
        match self {
            Self::Folders => t!("space.tab_folders"),
            Self::Large => t!("space.tab_large"),
            Self::Old => t!("space.tab_old"),
            Self::Duplicates => t!("space.tab_copies"),
            Self::Temporary => t!("space.tab_temp"),
        }
        .into_owned()
    }

    fn note(self) -> Option<String> {
        let note = match self {
            Self::Folders => return None,
            Self::Large => t!("space.large_note"),
            Self::Old => t!("space.old_note"),
            Self::Duplicates => t!("space.copies_note"),
            Self::Temporary => t!("space.temp_note"),
        };
        Some(note.into_owned())
    }
}

/// The files that have others the same.
#[derive(Default)]
enum Copies {
    /// Not looked for yet.
    #[default]
    Unknown,
    Looking(Arc<duplicates::Progress>),
    /// Each group with the one to keep first.
    Found(Vec<Vec<Found>>),
}

/// What a scan found, and where in it the page is.
#[derive(Default)]
struct Scanned {
    report: Report,
    /// The folder shown, by its place in the report.
    at: usize,
    /// The folders in it, biggest first.
    folders: Vec<usize>,
    /// The same for the levels the map shows.
    below: HashMap<usize, Vec<usize>>,
    /// The temporary items: `None` until they were looked for.
    temporary: Option<Vec<Found>>,
    copies: Copies,
}

impl Scanned {
    fn new(report: Report) -> Self {
        Self {
            folders: report.children(0),
            below: report.below(0, MAP_LEVELS),
            report,
            at: 0,
            temporary: None,
            copies: Copies::Unknown,
        }
    }
}

/// Files on their way to the Recycle Bin.
#[derive(Clone, Copy)]
struct Moving {
    count: usize,
    done: usize,
}

enum Stage {
    Start,
    /// With what the map shows meanwhile.
    Scanning(Arc<Progress>, Box<Scanned>),
    Done(Box<Scanned>),
}

pub(crate) struct SpacePage {
    services: Services,
    places: Vec<Place>,
    /// The user's folder, gone through for duplicates.
    home: PathBuf,
    /// Folders kept in the cloud: what is deleted there goes from the other devices too.
    cloud: Vec<PathBuf>,
    /// The folder for temporary files.
    temp: PathBuf,
    stage: Stage,
    /// What is or was scanned.
    root: PathBuf,
    tab: Tab,
    /// The files there twice are what the user is after: they show once the scan is done.
    after_copies: bool,
    /// The choice of [`MONTHS`].
    months: u32,
    /// The files listed by the tab shown (all but [`Tab::Folders`]).
    files: Rc<Vec<Found>>,
    /// On [`Tab::Duplicates`], the group each of the files is in: its place among them.
    groups: Rc<Vec<Range<usize>>>,
    picked: HashSet<PathBuf>,
    /// Asking whether to send what is picked to the Recycle Bin.
    asking: bool,
    /// What is on its way there; meanwhile nothing else is picked or sent.
    moving: Option<Moving>,
    /// How the last time ended: how many went, and how many stayed.
    moved: Option<(usize, usize)>,
    /// Something was sent there: the note that space comes free once it is emptied.
    recycled: bool,
    cancel: Arc<AtomicBool>,
    focus: FocusHandle,
    start_scroll: ScrollHandle,
    scroll: UniformListScrollHandle,
    scrollbar_drag: ScrollbarDrag,
    /// How large the map was drawn last.
    map: Rc<Cell<Size<Pixels>>>,
}

impl EventEmitter<SpaceEvent> for SpacePage {}

impl Focusable for SpacePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Drop for SpacePage {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Files of `found` last used before `before`, their date now the last use: Windows may know a
/// file was opened after it was changed. Background thread.
fn unused(services: &Services, found: Vec<Found>, before: SystemTime) -> Vec<Found> {
    found
        .into_iter()
        .filter_map(|mut file| {
            let opened = services.shell.file_details(&file.path).accessed;
            file.changed = file.changed.max(opened);
            file.changed.is_some_and(|at| at < before).then_some(file)
        })
        .collect()
}

/// The allocation unit of the drive `path` is on; 0 when unknown. Background thread.
fn cluster(services: &Services, path: &Path) -> u64 {
    crate::media::drive_root(path)
        .and_then(|root| services.shell.volume_info(&root))
        .map_or(0, |volume| volume.cluster)
}

impl SpacePage {
    pub(crate) fn new(
        services: Services,
        places: Vec<Place>,
        cloud: Vec<PathBuf>,
        temp: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            services,
            home: crate::workspace::home(),
            places,
            cloud,
            temp,
            stage: Stage::Start,
            root: PathBuf::new(),
            tab: Tab::Folders,
            after_copies: false,
            months: 6,
            files: Rc::default(),
            groups: Rc::default(),
            picked: HashSet::new(),
            asking: false,
            moving: None,
            moved: None,
            recycled: false,
            cancel: Arc::default(),
            focus: cx.focus_handle(),
            start_scroll: ScrollHandle::new(),
            scroll: UniformListScrollHandle::new(),
            scrollbar_drag: ScrollbarDrag::default(),
            map: Rc::default(),
        }
    }

    /// Goes through `root`.
    pub(crate) fn scan(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.stop();
        self.tab = Tab::Folders;
        self.after_copies = false;
        self.recycled = false;
        let progress = Arc::new(Progress::default());
        self.stage = Stage::Scanning(Arc::clone(&progress), Box::default());
        self.root.clone_from(&root);
        let cancel = Arc::clone(&self.cancel);
        let services = self.services.clone();
        let done = crate::ask::on_thread("space", move || {
            let before = SystemTime::now()
                .checked_sub(months(MONTHS[0]))
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let cluster = cluster(&services, &root);
            let mut report =
                space::scan(&*services.fs, &root, cluster, before, &cancel, &progress)?;
            report.old = unused(&services, std::mem::take(&mut report.old), before);
            Some(report)
        });
        let cancelled = Arc::clone(&self.cancel);
        cx.spawn(async move |this, cx| {
            let report = done.await.flatten();
            let _ = this.update(cx, |page, cx| {
                // Another scan may have begun since.
                if cancelled.load(Ordering::Relaxed) {
                    return;
                }
                page.stage = report.map_or(Stage::Start, |report| {
                    Stage::Done(Box::new(Scanned::new(report)))
                });
                if page.after_copies && matches!(page.stage, Stage::Done(_)) {
                    page.show_tab(Tab::Duplicates, cx);
                }
                cx.notify();
            });
        })
        .detach();
        // The numbers shown meanwhile.
        let counting = Arc::clone(&self.cancel);
        cx.spawn(async move |this, cx| {
            let mut turn = 0_u32;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                turn += 1;
                let on = this.update(cx, |page, cx| {
                    if counting.load(Ordering::Relaxed) {
                        return false;
                    }
                    let Stage::Scanning(progress, shown) = &mut page.stage else {
                        return false;
                    };
                    // Less often than the numbers: blocks that never rest can't be read.
                    if turn % 4 == 2 {
                        **shown = Scanned::new(progress.so_far());
                    }
                    cx.notify();
                    true
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Goes through `root` for the files that are there more than once.
    pub(crate) fn scan_for_copies(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.scan(root, cx);
        self.after_copies = true;
    }

    /// Ends what runs, and forgets what is picked.
    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.picked.clear();
        self.asking = false;
    }

    fn back_to_start(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.stage = Stage::Start;
        cx.notify();
    }

    fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.picked.clear();
        self.asking = false;
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        self.list_files();
        let missing = matches!(&self.stage, Stage::Done(s) if s.temporary.is_none());
        if tab == Tab::Temporary && missing {
            self.look_for_temporary(cx);
        }
        if tab == Tab::Duplicates {
            self.look_for_copies(cx);
        }
        cx.notify();
    }

    fn look_for_temporary(&self, cx: &mut Context<Self>) {
        let (services, dir) = (self.services.clone(), self.temp.clone());
        let cancel = Arc::clone(&self.cancel);
        let stopped = Arc::clone(&self.cancel);
        let found = crate::ask::on_thread("space-temporary", move || {
            let before = SystemTime::now()
                .checked_sub(TEMP_AGE)
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let cluster = cluster(&services, &dir);
            space::temporary(&*services.fs, &dir, cluster, before, &cancel)
        });
        cx.spawn(async move |this, cx| {
            let found = found.await.flatten().unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                if let Stage::Done(scanned) = &mut page.stage {
                    scanned.temporary = Some(found);
                }
                page.list_files();
                cx.notify();
            });
        })
        .detach();
    }

    /// Looks for the files that are the same, once for each scan.
    fn look_for_copies(&mut self, cx: &mut Context<Self>) {
        let Stage::Done(scanned) = &mut self.stage else {
            return;
        };
        if !matches!(scanned.copies, Copies::Unknown) {
            return;
        }
        let progress = Arc::new(duplicates::Progress::default());
        scanned.copies = Copies::Looking(Arc::clone(&progress));
        let (fs, root) = (Arc::clone(&self.services.fs), self.root.clone());
        let (cancel, stopped) = (Arc::clone(&self.cancel), Arc::clone(&self.cancel));
        let found = crate::ask::on_thread("space-copies", move || {
            duplicates::find(&*fs, &root, &cancel, &progress)
        });
        cx.spawn(async move |this, cx| {
            let found = found.await.flatten().unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                if let Stage::Done(scanned) = &mut page.stage {
                    scanned.copies = Copies::Found(found);
                }
                page.list_files();
                cx.notify();
            });
        })
        .detach();
        // How far it is, shown meanwhile.
        let counting = Arc::clone(&self.cancel);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let on = this.update(cx, |page, cx| {
                    let looking = matches!(&page.stage, Stage::Done(s)
                        if matches!(s.copies, Copies::Looking(_)));
                    if looking && page.tab == Tab::Duplicates {
                        cx.notify();
                    }
                    looking && !counting.load(Ordering::Relaxed)
                });
                if !on.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The files the same as the one at `ix`, itself among them; none on the other tabs.
    fn group(&self, ix: usize) -> &[Found] {
        self.groups
            .get(ix)
            .and_then(|group| self.files.get(group.clone()))
            .unwrap_or_default()
    }

    /// Whether the file at `ix` is the only one of its group not picked: it stays.
    fn stays(&self, ix: usize) -> bool {
        let group = self.group(ix);
        let mut left = group.iter().filter(|f| !self.picked.contains(&f.path));
        let first = left.next();
        first.is_some_and(|f| f.path == self.files[ix].path) && left.next().is_none()
    }

    /// The files of the tab shown.
    fn list_files(&mut self) {
        let Stage::Done(scanned) = &self.stage else {
            return;
        };
        let before = SystemTime::now()
            .checked_sub(months(self.months))
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let copies: &[Vec<Found>] = match &scanned.copies {
            Copies::Found(groups) if self.tab == Tab::Duplicates => groups,
            _ => &[],
        };
        let mut at = 0;
        let mut groups = Vec::new();
        for group in copies {
            groups.extend(std::iter::repeat_n(at..at + group.len(), group.len()));
            at += group.len();
        }
        self.groups = Rc::new(groups);
        self.files = Rc::new(match self.tab {
            Tab::Folders => Vec::new(),
            Tab::Large => scanned.report.largest.clone(),
            Tab::Old => scanned
                .report
                .old
                .iter()
                .filter(|f| f.changed.is_some_and(|at| at < before))
                .cloned()
                .collect(),
            Tab::Duplicates => copies.concat(),
            Tab::Temporary => scanned.temporary.clone().unwrap_or_default(),
        });
    }

    fn enter(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Stage::Done(scanned) = &mut self.stage {
            scanned.at = ix;
            scanned.folders = scanned.report.children(ix);
            scanned.below = scanned.report.below(ix, MAP_LEVELS);
            self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            cx.notify();
        }
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        let Stage::Done(scanned) = &self.stage else {
            return;
        };
        if self.tab == Tab::Folders
            && let Some(parent) = scanned.report.parent(scanned.at)
        {
            self.enter(parent, cx);
        }
    }

    fn pick(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.moving.is_some() {
            return;
        }
        // Of files that are the same one always stays.
        let at = self.files.iter().position(|f| f.path == path);
        if at.is_some_and(|ix| self.stays(ix)) {
            return;
        }
        if !self.picked.remove(path) {
            self.picked.insert(path.to_path_buf());
        }
        self.asking = false;
        cx.notify();
    }

    /// Picks every file that may go, or none when they all are: of those that are the same, all
    /// but the first.
    fn pick_all(&mut self, cx: &mut Context<Self>) {
        let all: HashSet<PathBuf> = self
            .files
            .iter()
            .enumerate()
            .filter(|(ix, f)| !f.kept && self.groups.get(*ix).is_none_or(|g| g.start != *ix))
            .map(|(_, f)| f.path.clone())
            .collect();
        self.picked = if self.picked == all {
            HashSet::new()
        } else {
            all
        };
        self.asking = false;
        cx.notify();
    }

    fn picked_bytes(&self) -> u64 {
        let picked = self.files.iter().filter(|f| self.picked.contains(&f.path));
        picked.map(|f| f.bytes).sum()
    }

    fn in_cloud(&self, path: &Path) -> bool {
        self.cloud.iter().any(|root| path.starts_with(root))
    }

    /// The button: asks first, unless the setting has the window ask anyway.
    fn recycle(&mut self, cx: &mut Context<Self>) {
        let window_asks = SettingsStore::try_global(cx)
            .is_some_and(|store| store.read(cx).settings.confirm_recycle);
        if !self.asking && !window_asks {
            self.asking = true;
            cx.notify();
            return;
        }
        self.asking = false;
        self.moved = None;
        let going: Vec<Found> = self
            .files
            .iter()
            .filter(|f| !f.kept && self.picked.contains(&f.path))
            .cloned()
            .collect();
        if going.is_empty() || self.moving.is_some() {
            return;
        }
        // Not yet when the window still asks: the answer may be no.
        if !window_asks {
            self.moving = Some(Moving {
                count: going.len(),
                done: 0,
            });
        }
        if self.tab == Tab::Duplicates {
            self.recycle_copies(going, cx);
            return;
        }
        cx.emit(SpaceEvent::Recycle(
            going.iter().map(|f| f.path.clone()).collect(),
        ));
        self.follow(going, cx);
        cx.notify();
    }

    /// Sends the copies `going` there, but for those that changed since they were compared, or
    /// whose others did.
    fn recycle_copies(&self, going: Vec<Found>, cx: &mut Context<Self>) {
        let mut groups: Vec<Vec<Found>> = Vec::new();
        for (ix, group) in self.groups.iter().enumerate() {
            if group.start == ix {
                groups.push(self.files[group.clone()].to_vec());
            }
        }
        let fs = Arc::clone(&self.services.fs);
        let stopped = Arc::clone(&self.cancel);
        let paths: Vec<PathBuf> = going.iter().map(|f| f.path.clone()).collect();
        let sure = crate::ask::on_thread("space-copies-check", move || {
            let sure = groups.iter().flat_map(|group| {
                let here: Vec<PathBuf> = group
                    .iter()
                    .filter(|f| paths.contains(&f.path))
                    .map(|f| f.path.clone())
                    .collect();
                if here.is_empty() {
                    return Vec::new();
                }
                duplicates::still_spare(&*fs, group, &here)
            });
            sure.collect::<HashSet<PathBuf>>()
        });
        cx.spawn(async move |this, cx| {
            let sure = sure.await.unwrap_or_default();
            let _ = this.update(cx, |page, cx| {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let (going, changed): (Vec<_>, Vec<_>) =
                    going.into_iter().partition(|f| sure.contains(&f.path));
                if !changed.is_empty() {
                    log::info!("{} copies changed since and stay", changed.len());
                    // What is the same now has to be looked for again.
                    if going.is_empty() {
                        if let Stage::Done(scanned) = &mut page.stage {
                            scanned.copies = Copies::Unknown;
                        }
                        page.moving = None;
                        page.show_tab(Tab::Duplicates, cx);
                        return;
                    }
                }
                cx.emit(SpaceEvent::Recycle(
                    going.iter().map(|f| f.path.clone()).collect(),
                ));
                page.follow(going, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Takes each of `going` off the lists once it is gone: the window may still ask about them,
    /// and one in use stays.
    fn follow(&self, mut going: Vec<Found>, cx: &mut Context<Self>) {
        let fs = Arc::clone(&self.services.fs);
        let stopped = Arc::clone(&self.cancel);
        cx.spawn(async move |this, cx| {
            let (count, mut still) = (going.len(), 0);
            while still < GONE_TURNS {
                still += 1;
                cx.background_executor().timer(GONE_EVERY).await;
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let fs = Arc::clone(&fs);
                let looked = std::mem::take(&mut going);
                let found = crate::ask::on_thread("space-gone", move || {
                    looked.into_iter().partition::<Vec<_>, _>(|f| {
                        matches!(fs.stat(&f.path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                    })
                });
                let Some((gone, left)) = found.await else {
                    return;
                };
                going = left;
                if gone.is_empty() {
                    continue;
                }
                still = 0;
                let done = count - going.len();
                let told = this.update(cx, |page, cx| {
                    page.moving = Some(Moving { count, done });
                    page.forget(&gone, cx);
                });
                if told.is_err() {
                    return;
                }
                if going.is_empty() {
                    break;
                }
            }
            let _ = this.update(cx, |page, cx| {
                // Never begun: the answer was no.
                if page.moving.take().is_some() {
                    page.moved = Some((count - going.len(), going.len()));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn forget(&mut self, gone: &[Found], cx: &mut Context<Self>) {
        let Stage::Done(scanned) = &mut self.stage else {
            return;
        };
        for found in gone {
            scanned.report.forget(found);
            if let Some(temporary) = &mut scanned.temporary {
                temporary.retain(|f| f.path != found.path);
            }
            if let Copies::Found(groups) = &mut scanned.copies {
                for group in groups.iter_mut() {
                    group.retain(|f| f.path != found.path);
                }
                groups.retain(|group| group.len() > 1);
            }
            self.picked.remove(&found.path);
        }
        scanned.folders = scanned.report.children(scanned.at);
        scanned.below = scanned.report.below(scanned.at, MAP_LEVELS);
        self.recycled = true;
        self.list_files();
        cx.notify();
    }

    fn when(&self, at: Option<SystemTime>) -> String {
        at.map_or_else(String::new, |at| self.services.shell.format_time_short(at))
    }
}

/// The frame of what can be done with the files listed.
fn action_bar() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap(theme::s_12())
        .p(theme::s_12())
        .rounded(theme::r_8())
        .bg(theme::wash())
        .border_1()
        .border_color(theme::line())
}

/// A bar `share` full of `color`.
fn meter(share: f32, color: gpui::Rgba) -> impl IntoElement {
    div()
        .w_full()
        .h(theme::s_6())
        .rounded(theme::R_FULL)
        .bg(theme::wash_strong())
        .child(
            div()
                .h_full()
                .w(relative(share.clamp(0., 1.)))
                .min_w(theme::s_2())
                .rounded(theme::R_FULL)
                .bg(color),
        )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a share for a bar needs few digits"
)]
fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.
    } else {
        (part as f64 / whole as f64) as f32
    }
}

fn percent(share: f32) -> String {
    let percent = share * 100.;
    if percent > 0. && percent < 1. {
        "<1 %".to_owned()
    } else {
        format!("{percent:.0} %")
    }
}

fn small(text: String) -> gpui::Div {
    div()
        .text_size(theme::fs_12())
        .text_color(theme::text_muted())
        .child(text)
}

fn sign(icon: Icon, color: gpui::Rgba) -> impl IntoElement {
    svg()
        .path(icon.path())
        .flex_none()
        .size(theme::icon_sm())
        .text_color(color)
}

/// A sign at the end of a row with what it means on hover.
fn marked(id: (&'static str, usize), icon: Icon, tip: String) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .tooltip(crate::workspace::tooltip(tip))
        .child(sign(icon, theme::text_subtle()))
        .into_any_element()
}

/// A block of the map at `place`, with its name and size where they fit: side by side over what
/// is in it (`opens`), or one under the other.
fn block(
    id: SharedString,
    place: map::Place,
    tone: gpui::Rgba,
    name: &str,
    size: String,
    opens: bool,
) -> gpui::Stateful<gpui::Div> {
    let line = f32::from(theme::s_16());
    let named = place.w >= 44. && place.h >= line + 4.;
    let sized = place.w >= 56. && (opens || place.h >= line * 2. + 6.);
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector)
        .absolute()
        .left(px(place.x))
        .top(px(place.y))
        // A hair of the ground between one block and the next.
        .w(px((place.w - 1.5).max(1.)))
        .h(px((place.h - 1.5).max(1.)))
        .rounded(theme::r_4())
        .border_1()
        .border_color(theme::line())
        .overflow_hidden()
        .bg(tone)
        .when(named, |d| {
            d.px(theme::s_6())
                .pt(theme::s_2())
                .text_size(theme::fs_12())
                .child(
                    div()
                        .flex()
                        .gap_x(theme::s_6())
                        .when(!opens, gpui::Styled::flex_col)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(theme::FW_STRONG)
                                .child(name.to_owned()),
                        )
                        .when(sized, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_color(theme::text_muted())
                                    .child(size),
                            )
                        }),
                )
        })
}

/// The height of a row of the lists.
fn row_height() -> gpui::Pixels {
    theme::h_ctl() + theme::s_12()
}

impl SpacePage {
    /// The way straight to the files that are there more than once.
    fn copies_card(&self, cx: &Context<Self>) -> AnyElement {
        let title = t!("space.find_copies").into_owned();
        let root = self.home.clone();
        div()
            .id("space-copies")
            .debug_selector(|| "space-copies".to_owned())
            .a11y_button(SharedString::from(title.clone()))
            .key_stop()
            .map(|d| Self::card(d, Icon::Copy))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(div().font_weight(theme::FW_STRONG).child(title))
                    .child(small(t!("space.find_copies_note").into_owned())),
            )
            .child(sign(Icon::ChevronRight, theme::text_subtle()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.scan_for_copies(root.clone(), cx);
            }))
            .into_any_element()
    }

    /// The look of a card of the first page, with its icon.
    fn card(card: gpui::Stateful<gpui::Div>, icon: Icon) -> gpui::Stateful<gpui::Div> {
        card.w_full()
            .p(theme::s_16())
            .flex()
            .items_center()
            .gap(theme::s_16())
            .rounded(theme::r_12())
            .border_1()
            .border_color(theme::line_strong())
            .cursor_pointer()
            .hover(|s| {
                s.border_color(theme::signal_line())
                    .bg(theme::signal_tint())
            })
            .child(
                svg()
                    .path(icon.path())
                    .flex_none()
                    .size(theme::icon_lg())
                    .text_color(theme::signal()),
            )
    }

    fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let places = self.places.iter().enumerate().map(|(ix, place)| {
            let path = place.path.clone();
            let used = place.space.map(|(free, total)| {
                let used = total.saturating_sub(free);
                (
                    share(used, total),
                    t!(
                        "space.used",
                        used = format_size(used),
                        total = format_size(total)
                    )
                    .into_owned(),
                )
            });
            let said = used.as_ref().map(|(_, text)| text.clone());
            let label = crate::a11y::item_label(
                &place.label,
                &[SharedString::from(said.unwrap_or_default())],
            );
            div()
                .id(("space-place", ix))
                .debug_selector(move || format!("space-place-{ix}"))
                .a11y_button(label)
                .key_stop()
                .map(|d| Self::card(d, place.icon))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(theme::s_6())
                        .child(
                            div()
                                .truncate()
                                .font_weight(theme::FW_STRONG)
                                .child(place.label.clone()),
                        )
                        .map(|d| match used {
                            Some((share, text)) => {
                                let color = if share > 0.9 {
                                    theme::danger()
                                } else {
                                    theme::signal()
                                };
                                d.child(meter(share, color)).child(small(text))
                            }
                            None => d.child(small(place.path.display().to_string()).truncate()),
                        }),
                )
                .child(sign(Icon::ChevronRight, theme::text_subtle()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.scan(path.clone(), cx);
                }))
        });
        let places: Vec<_> = places.collect();
        crate::keynav::set_view(Some(self.start_scroll.clone()));
        let title = t!("space.heading").into_owned();
        div()
            .id("space-start")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.start_scroll)
            .child(
                div()
                    .w_full()
                    .p(theme::s_32())
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(theme::width_for_text(620.))
                            .flex()
                            .flex_col()
                            .gap(theme::s_12())
                            .child(
                                div()
                                    .id("space-title")
                                    .a11y(gpui::Role::Heading, title.clone())
                                    .aria_level(1)
                                    .map(theme::type_page_title)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .pb(theme::s_8())
                                    .text_size(theme::fs_13())
                                    .text_color(theme::text_muted())
                                    .child(t!("space.intro").into_owned()),
                            )
                            .children(places)
                            .child(self.copies_card(cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_scanning(
        &self,
        progress: &Progress,
        shown: &Scanned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = usize::try_from(progress.files.load(Ordering::Relaxed)).unwrap_or(usize::MAX);
        let bytes = progress.bytes.load(Ordering::Relaxed);
        // How far a drive's scan is, from what it has in use.
        let used = self
            .places
            .iter()
            .find(|p| p.path == self.root)
            .and_then(|p| p.space)
            .map(|(free, total)| share(bytes, total.saturating_sub(free)).min(0.99));
        let title = t!("space.scanning", place = self.root.display()).into_owned();
        let high = window.viewport_size().height;
        let map = self.render_map(shown, high, high * 0.6, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::s_16())
            .p(theme::s_32())
            .child(crate::workspace::companion::busy(
                if map.is_some() { 56. } else { 84. },
                window,
                cx,
            ))
            .child(
                div()
                    .id("space-scanning")
                    .a11y_live(gpui::Role::Status, title.clone())
                    .max_w_full()
                    .truncate()
                    .font_weight(theme::FW_STRONG)
                    .child(title),
            )
            .children(used.map(|share| {
                div()
                    .w(theme::width_for_text(320.))
                    .child(meter(share, theme::signal()))
            }))
            .child(small(
                t!(
                    "space.counted",
                    count = format_count(files),
                    size = format_size(bytes)
                )
                .into_owned(),
            ))
            .child(
                Button::new("space-stop", t!("props.stop").into_owned())
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back_to_start(cx))),
            )
            .children(map)
            .into_any_element()
    }

    /// The whole of what was scanned: its size, by kind of file.
    #[expect(clippy::too_many_lines, reason = "one element tree, top to bottom")]
    fn render_summary(&self, scanned: &Scanned, cx: &mut Context<Self>) -> AnyElement {
        let Some(whole) = scanned.report.folder(0) else {
            return div().into_any_element();
        };
        let kinds: Vec<(Category, u64)> = Category::ALL
            .into_iter()
            .map(|kind| (kind, scanned.report.categories[kind.index()]))
            .filter(|(_, bytes)| *bytes > 0)
            .collect();
        let sum: u64 = kinds.iter().map(|(_, bytes)| bytes).sum();
        let root = self.root.clone();
        let files = usize::try_from(whole.files).unwrap_or(usize::MAX);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(theme::s_12())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(theme::s_2())
                            .child(
                                div()
                                    .truncate()
                                    .map(theme::type_page_title)
                                    .child(format_size(whole.bytes)),
                            )
                            .child(
                                small(format!(
                                    "{} · {}",
                                    self.root.display(),
                                    t!("space.files", count = format_count(files))
                                ))
                                .truncate(),
                            ),
                    )
                    .child(
                        Button::new("space-other", t!("space.other").into_owned())
                            .variant(ButtonVariant::Quiet)
                            .key_stop()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.back_to_start(cx);
                            })),
                    )
                    .child(
                        Button::new("space-again", t!("space.again").into_owned())
                            .icon(Icon::Refresh)
                            .key_stop()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.scan(root.clone(), cx);
                            })),
                    ),
            )
            .child(
                div()
                    .h(theme::s_12())
                    .w_full()
                    .flex()
                    .gap(theme::s_2())
                    .rounded(theme::r_4())
                    .overflow_hidden()
                    .children(kinds.iter().map(|(kind, bytes)| {
                        div()
                            .h_full()
                            .w(relative(share(*bytes, sum)))
                            .bg(category_color(*kind))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(theme::s_16())
                    .gap_y(theme::s_4())
                    .children(kinds.iter().map(|(kind, bytes)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .child(
                                div()
                                    .size(theme::s_8())
                                    .rounded(theme::R_FULL)
                                    .bg(category_color(*kind)),
                            )
                            .child(small(format!(
                                "{} {}",
                                category_name(*kind),
                                format_size(*bytes)
                            )))
                    })),
            )
            .when(whole.partial, |d| {
                d.child(small(t!("space.partial").into_owned()))
            })
            .into_any_element()
    }

    /// One choice of a row of them.
    fn choice(
        id: (&'static str, usize),
        label: String,
        on: bool,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .debug_selector(move || format!("{}-{}", id.0, id.1))
            .a11y_lazy(gpui::Role::RadioButton, || label.clone())
            .aria_toggled(crate::a11y::toggled(on))
            .key_stop()
            .h(theme::h_ctl_md())
            .px(theme::s_12())
            .flex()
            .items_center()
            .cursor_pointer()
            .text_size(theme::fs_12())
            .whitespace_nowrap()
            .map(|d| segment(d, on, theme::text_muted()))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| act(this, cx)))
            .into_any_element()
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .enumerate()
            .map(|(ix, tab)| {
                let on = tab == self.tab;
                Self::choice(
                    ("space-tab", ix),
                    tab.label(),
                    on,
                    move |this, cx| this.show_tab(tab, cx),
                    cx,
                )
            })
            .collect();
        let ages: Vec<_> = MONTHS
            .into_iter()
            .enumerate()
            .filter(|_| self.tab == Tab::Old)
            .map(|(ix, count)| {
                Self::choice(
                    ("space-months", ix),
                    t!("space.months", count = count).into_owned(),
                    count == self.months,
                    move |this, cx| {
                        this.months = count;
                        this.show_tab(Tab::Old, cx);
                    },
                    cx,
                )
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(theme::s_8())
            .child(Segmented::new().children(tabs))
            .when(!ages.is_empty(), |d| {
                d.child(Segmented::new().children(ages))
            })
            .into_any_element()
    }

    /// The folders above the one shown, each a way back to it.
    fn render_trail(scanned: &Scanned, cx: &mut Context<Self>) -> AnyElement {
        let mut trail = vec![scanned.at];
        while let Some(parent) = trail.last().and_then(|&ix| scanned.report.parent(ix)) {
            trail.push(parent);
        }
        trail.reverse();
        let last = trail.len() - 1;
        let mut parts: Vec<AnyElement> = Vec::new();
        for (depth, ix) in trail.into_iter().enumerate() {
            if depth > 0 {
                parts.push(sign(Icon::ChevronRight, theme::text_subtle()).into_any_element());
            }
            // The place scanned by its name: its whole path is over the tabs.
            let whole = scanned.report.name(ix);
            let name = Path::new(whole).file_name().map_or_else(
                || whole.to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            parts.push(if depth == last {
                div()
                    .text_size(theme::fs_13())
                    .font_weight(theme::FW_STRONG)
                    .child(name)
                    .into_any_element()
            } else {
                Button::new(("space-up", depth), name)
                    .variant(ButtonVariant::Subtle)
                    .key_stop()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.enter(ix, cx)))
                    .into_any_element()
            });
        }
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(theme::s_4())
            .children(parts)
            .into_any_element()
    }

    /// The end of a row: how much of the whole, and how big.
    fn row_end(share: f32, bytes: u64) -> [gpui::Div; 2] {
        [
            small(percent(share))
                .w(theme::width_for_text(44.))
                .flex_none()
                .text_right(),
            div()
                .w(theme::width_for_text(76.))
                .flex_none()
                .text_right()
                .text_size(theme::fs_13())
                .child(format_size(bytes)),
        ]
    }

    /// Row `row` of the folders: one of them, or the files loose in the one shown.
    #[expect(clippy::too_many_lines, reason = "one row, left to right")]
    fn folder_row(
        &self,
        scanned: &Scanned,
        row: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let whole = scanned.report.folder(scanned.at)?;
        let ix = scanned.folders.get(row).copied();
        let (name, bytes) = match ix {
            Some(ix) => (
                scanned.report.name(ix).to_owned(),
                scanned.report.folder(ix)?.bytes,
            ),
            None => (t!("space.loose").into_owned(), whole.loose),
        };
        let part = share(bytes, whole.bytes);
        let changed = ix.and_then(|ix| scanned.report.folder(ix)?.changed);
        let path = ix.map(|ix| scanned.report.path(ix));
        let system = path.as_deref().is_some_and(space::is_system_place);
        let icon = match ix {
            Some(_) => entry_icon(
                &Entry::new(name.as_str(), EntryKind::Dir, 0, None, 0),
                theme::icon(),
            ),
            None => div()
                .size(theme::icon())
                .flex_none()
                .child(sign(Icon::FileExt, theme::text_muted()))
                .into_any_element(),
        };
        let label = crate::a11y::item_label(
            &name,
            &[format_size(bytes).into(), SharedString::from(percent(part))],
        );
        Some(
            div()
                .id(("space-folder", row))
                .debug_selector(move || format!("space-folder-{row}"))
                .h(row_height())
                .w_full()
                .px(theme::s_12())
                .flex()
                .items_center()
                .gap(theme::s_12())
                .rounded(theme::r_8())
                .map(|d| match ix {
                    Some(ix) => d
                        .a11y_row_button(label.into())
                        .key_stop()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::wash()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.enter(ix, cx);
                        })),
                    None => d.a11y_row_text(label.into()),
                })
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(theme::s_4())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme::s_6())
                                .text_size(theme::fs_13())
                                .child(div().min_w_0().truncate().child(name))
                                .when(system, |d| {
                                    d.child(marked(
                                        ("space-system", row),
                                        Icon::Lock,
                                        t!("space.system").into_owned(),
                                    ))
                                }),
                        )
                        .child(meter(part, theme::signal())),
                )
                .child(
                    small(self.when(changed))
                        .w(theme::width_for_text(120.))
                        .flex_none()
                        .text_right(),
                )
                .children(Self::row_end(part, bytes))
                .child(
                    div()
                        .w(theme::h_ctl_md())
                        .flex_none()
                        .children(path.map(|path| {
                            IconButton::new(
                                ("space-open", row),
                                Icon::TabOpen,
                                t!("menu.open_in_new_tab").into_owned(),
                            )
                            .quiet()
                            .key_stop()
                            .on_click(cx.listener(
                                move |_, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(SpaceEvent::Open(path.clone()));
                                },
                            ))
                        })),
                )
                .into_any_element(),
        )
    }

    #[expect(clippy::too_many_lines, reason = "one row, left to right")]
    fn file_row(&self, row: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.files.get(row)?;
        let (parent, name) = arke_core::path::folder_and_name(&found.path)?;
        let picked = self.picked.contains(&found.path);
        let kind = if found.is_dir {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        let icon = entry_icon(
            &Entry::new(name.as_str(), kind, found.bytes, None, 0),
            theme::icon(),
        );
        let when = self.when(found.changed);
        let label = crate::a11y::item_label(
            &name,
            &[
                format_size(found.bytes).into(),
                SharedString::from(when.clone()),
            ],
        );
        let state = if picked {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        };
        let (pick, show) = (found.path.clone(), found.path.clone());
        let group: SharedString = format!("space-file-{row}").into();
        let kept = found.kept;
        let stays = self.stays(row);
        let copies = self
            .groups
            .get(row)
            .filter(|group| group.start == row)
            .map(|group| t!("space.copies", count = format_count(group.len())).into_owned());
        Some(
            div()
                .id(("space-file", row))
                .debug_selector(move || format!("space-file-{row}"))
                .group(group.clone())
                .h(row_height())
                .w_full()
                .px(theme::s_12())
                .flex()
                .items_center()
                .gap(theme::s_12())
                .rounded(theme::r_8())
                // Where the next group of files that are the same begins.
                .when(self.groups.get(row).is_some_and(|g| g.start == row && row > 0), |d| {
                    d.border_t_1().border_color(theme::line_strong())
                })
                .when(picked, |d| d.bg(theme::signal_wash()))
                .map(|d| {
                    if kept {
                        d.a11y_row_text(label.into())
                    } else {
                        d.a11y_toggle(label, picked)
                            .key_stop()
                            .cursor_pointer()
                            .when(!picked, |d| d.hover(|s| s.bg(theme::wash())))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.pick(&pick, cx);
                            }))
                    }
                })
                .child(if kept {
                    marked(
                        ("space-kept", row),
                        Icon::Lock,
                        t!("space.kept").into_owned(),
                    )
                } else {
                    check_box(state, Some(group)).into_any_element()
                })
                .child(icon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme::s_6())
                                .text_size(theme::fs_13())
                                .child(div().min_w_0().truncate().child(name))
                                .when(self.in_cloud(&found.path), |d| {
                                    d.child(marked(
                                        ("space-cloud", row),
                                        Icon::Cloud,
                                        t!("space.cloud").into_owned(),
                                    ))
                                }),
                        )
                        .child(small(parent.display().to_string()).truncate()),
                )
                .children(copies.map(small).map(gpui::Styled::flex_none))
                .children(stays.then(|| {
                    div()
                        .flex_none()
                        .px(theme::s_8())
                        .py(theme::s_2())
                        .rounded(theme::R_FULL)
                        .bg(theme::signal_tint())
                        .text_size(theme::fs_12())
                        .child(t!("space.stays").into_owned())
                }))
                .child(small(when).flex_none())
                .child(
                    div()
                        .w(theme::width_for_text(76.))
                        .flex_none()
                        .text_right()
                        .text_size(theme::fs_13())
                        .child(format_size(found.bytes)),
                )
                .child(
                    IconButton::new(
                        ("space-show", row),
                        Icon::Folder,
                        t!("menu.open_file_location").into_owned(),
                    )
                    .quiet()
                    .key_stop()
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(SpaceEvent::Show(show.clone()));
                    })),
                )
                .into_any_element(),
        )
    }

    fn render_list(
        &self,
        scanned: &Scanned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = match self.tab {
            Tab::Folders => {
                let loose = scanned
                    .report
                    .folder(scanned.at)
                    .is_some_and(|f| f.loose > 0);
                scanned.folders.len() + usize::from(loose)
            }
            _ => self.files.len(),
        };
        if rows == 0 {
            let text = match &scanned.copies {
                Copies::Looking(progress) if self.tab == Tab::Duplicates => {
                    let read = progress.read.load(Ordering::Relaxed);
                    let total = progress.total.load(Ordering::Relaxed);
                    if total == 0 {
                        t!("space.looking")
                    } else {
                        t!(
                            "space.comparing",
                            share = percent(share(read, total).min(0.99))
                        )
                    }
                }
                _ if self.tab == Tab::Temporary && scanned.temporary.is_none() => {
                    t!("space.looking")
                }
                _ => t!("space.nothing"),
            };
            let far = match &scanned.copies {
                Copies::Looking(progress) if self.tab == Tab::Duplicates => Some(share(
                    progress.read.load(Ordering::Relaxed),
                    progress.total.load(Ordering::Relaxed),
                )),
                _ => None,
            };
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(theme::s_12())
                .when_some(far, |d, far| {
                    d.child(crate::workspace::companion::busy(56., window, cx))
                        .child(
                            div()
                                .w(theme::width_for_text(320.))
                                .child(meter(far, theme::signal())),
                        )
                })
                .child(small(text.into_owned()))
                .into_any_element();
        }
        let list = item_list(
            "space-rows",
            rows,
            &self.scroll,
            cx.processor(|this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|row| match (&this.stage, this.tab) {
                        (Stage::Done(scanned), Tab::Folders) => this.folder_row(scanned, row, cx),
                        _ => this.file_row(row, cx),
                    })
                    .collect()
            }),
        );
        scrolled(list, &self.scroll, &self.scrollbar_drag)
            .debug_selector(|| "space-list".to_owned())
            .into_any_element()
    }

    /// What the tab shows as blocks, each as large as what it takes: the folders with those in
    /// them, or the files. None in a low window, where the list needs the room.
    fn render_map(
        &self,
        scanned: &Scanned,
        window_high: Pixels,
        high: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if window_high < theme::scaled_px(620.) {
            return None;
        }
        let size = self.map.get();
        let room = map::Place {
            x: 0.,
            y: 0.,
            w: f32::from(size.width),
            h: f32::from(size.height),
        };
        let mut blocks = Vec::new();
        if self.tab == Tab::Folders {
            self.folder_blocks(
                scanned,
                scanned.at,
                room,
                (0, theme::wash()),
                &mut blocks,
                cx,
            );
        } else {
            self.file_blocks(room, &mut blocks, cx);
        }
        if blocks.is_empty() && size.width > px(0.) {
            return None;
        }
        let measure = {
            let (size, this) = (Rc::clone(&self.map), cx.entity().downgrade());
            canvas(
                move |bounds, _, cx| {
                    if size.replace(bounds.size) != bounds.size {
                        cx.defer(move |cx| {
                            let _ = this.update(cx, |_, cx| cx.notify());
                        });
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        };
        Some(
            div()
                .id("space-map")
                .debug_selector(|| "space-map".to_owned())
                // The list under it says the same to a screen reader and takes the keys.
                .a11y(gpui::Role::Image, t!("space.map"))
                .relative()
                .flex_none()
                .w_full()
                .h(high)
                .rounded(theme::r_8())
                .overflow_hidden()
                .child(measure)
                .children(blocks)
                .into_any_element(),
        )
    }

    /// The blocks of the folders in the one at `at` and of its loose files, in `room`; `depth`
    /// folders into the map, over the color `tone`.
    fn folder_blocks(
        &self,
        scanned: &Scanned,
        at: usize,
        room: map::Place,
        (depth, tone): (u8, gpui::Rgba),
        blocks: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let Some(whole) = scanned.report.folder(at) else {
            return;
        };
        let mut parts: Vec<(Option<usize>, u64)> = scanned
            .below
            .get(&at)
            .into_iter()
            .flatten()
            .filter_map(|&ix| Some((Some(ix), scanned.report.folder(ix)?.bytes)))
            .collect();
        if whole.loose > 0 {
            let place = parts.partition_point(|(_, bytes)| *bytes >= whole.loose);
            parts.insert(place, (None, whole.loose));
        }
        // Still counting: the numbers are at least that, and there is nothing to go into yet.
        let live = matches!(self.stage, Stage::Scanning(..));
        let sizes: Vec<u64> = parts.iter().map(|(_, bytes)| *bytes).collect();
        let places = map::places(&sizes, room, MAP_LEAST);
        for (rank, ((ix, bytes), place)) in parts.into_iter().zip(places).enumerate() {
            // The biggest ones stand out; what is in a folder is a little lighter than it.
            let tone = match (ix, depth) {
                (None, _) => theme::wash_strong(),
                (Some(_), 0) => {
                    let strength = [0.46, 0.36, 0.28, 0.22, 0.17];
                    let strength = strength.get(rank).copied().unwrap_or(0.12);
                    theme::blend(theme::paper(), theme::signal(), strength)
                }
                (Some(_), _) => theme::blend(tone, theme::text(), 0.06),
            };
            let name = ix.map_or_else(
                || t!("space.loose").into_owned(),
                |ix| scanned.report.name(ix).to_owned(),
            );
            let head = f32::from(theme::s_20());
            let inner = place.inside(f32::from(theme::s_2()), head);
            let opens = ix.is_some_and(|ix| scanned.below.contains_key(&ix))
                && inner.w >= 48.
                && inner.h >= 28.;
            let size = format!("{}{}", format_size(bytes), if live { "+" } else { "" });
            let tip = format!("{name} · {size} · {}", percent(share(bytes, whole.bytes)));
            let id = SharedString::from(format!("space-block-{at}-{rank}"));
            let block =
                block(id, place, tone, &name, size, opens).tooltip(crate::workspace::tooltip(tip));
            blocks.push(match ix {
                Some(ix) if !live => block
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::signal()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.enter(ix, cx)))
                    .into_any_element(),
                _ => block.into_any_element(),
            });
            if let Some(ix) = ix.filter(|_| opens) {
                self.folder_blocks(scanned, ix, inner, (depth + 1, tone), blocks, cx);
            }
        }
    }

    /// The blocks of the files listed, in the color of their kind; a press picks one, as in the
    /// list.
    fn file_blocks(&self, room: map::Place, blocks: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let mut files: Vec<&Found> = self.files.iter().collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.bytes));
        files.truncate(MAP_FILES);
        let sizes: Vec<u64> = files.iter().map(|f| f.bytes).collect();
        let places = map::places(&sizes, room, MAP_LEAST);
        for (rank, (found, place)) in files.into_iter().zip(places).enumerate() {
            let name = found.path.file_name().unwrap_or_default().to_string_lossy();
            let ext = found.path.extension().unwrap_or_default();
            let kind = Category::of_extension(&ext.to_string_lossy().to_lowercase());
            let picked = self.picked.contains(&found.path);
            let strength = if picked { 0.7 } else { 0.34 };
            let tone = theme::blend(theme::paper(), category_color(kind), strength);
            let id = SharedString::from(format!("space-file-block-{rank}"));
            let tip = format!("{} · {}", found.path.display(), format_size(found.bytes));
            let block = block(id, place, tone, &name, format_size(found.bytes), false)
                .tooltip(crate::workspace::tooltip(tip))
                .when(picked, |d| d.border_color(theme::text()));
            blocks.push(if found.kept {
                block.opacity(0.6).into_any_element()
            } else {
                let path = found.path.clone();
                block
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::signal()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pick(&path, cx);
                    }))
                    .into_any_element()
            });
        }
    }

    /// How far what is on its way to the Recycle Bin is.
    fn render_moving(moving: Moving) -> AnyElement {
        let text = t!(
            "space.moving",
            done = format_count(moving.done),
            count = format_count(moving.count)
        )
        .into_owned();
        action_bar()
            .flex_col()
            .items_start()
            .child(
                div()
                    .id("space-moving")
                    .debug_selector(|| "space-moving".to_owned())
                    .a11y_live(gpui::Role::Status, text.clone())
                    .font_weight(theme::FW_STRONG)
                    .text_size(theme::fs_13())
                    .child(text),
            )
            .child(meter(
                share(moving.done as u64, moving.count as u64),
                theme::signal(),
            ))
            .into_any_element()
    }

    /// What can be done with what is picked.
    #[expect(clippy::too_many_lines, reason = "one element tree, top to bottom")]
    fn render_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.tab == Tab::Folders {
            return None;
        }
        if let Some(moving) = self.moving {
            return Some(Self::render_moving(moving));
        }
        if self.picked.is_empty() {
            let any = self.files.iter().any(|f| !f.kept);
            return Some(
                action_bar()
                    .when(any, |d| d.child(self.pick_all_button(cx)))
                    .when(self.tab == Tab::Duplicates && any, |d| {
                        let spare = self.groups.iter().zip(self.files.iter()).enumerate();
                        let spare = spare
                            .filter(|(ix, (group, _))| group.start != *ix)
                            .map(|(_, (_, file))| file.bytes)
                            .sum();
                        d.child(small(
                            t!("space.spare", size = format_size(spare)).into_owned(),
                        ))
                    })
                    .when_some(self.moved, |d, (gone, left)| {
                        let gone = t!("space.moved", count = format_count(gone)).into_owned();
                        let left = (left > 0).then(|| {
                            t!("space.not_moved", count = format_count(left)).into_owned()
                        });
                        d.child(
                            div()
                                .text_size(theme::fs_13())
                                .font_weight(theme::FW_STRONG)
                                .child(gone),
                        )
                        .children(left.map(|text| small(text).text_color(theme::danger())))
                    })
                    .when(self.recycled, |d| {
                        d.child(small(t!("space.freed_note").into_owned())).child(
                            Button::new("space-bin", t!("recycle.title").into_owned())
                                .icon(Icon::Trash)
                                .key_stop()
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(SpaceEvent::OpenBin);
                                })),
                        )
                    })
                    .into_any_element(),
            );
        }
        let count = format_count(self.picked.len());
        let size = format_size(self.picked_bytes());
        let cloud = self.picked.iter().any(|p| self.in_cloud(p));
        let text = if self.asking {
            t!("space.ask", count = count, size = size)
        } else {
            t!("space.picked", count = count, size = size)
        }
        .into_owned();
        let go = Button::new("space-recycle", t!("op.recycle").into_owned())
            .variant(if self.asking {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .icon(Icon::Trash)
            .key_stop()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.recycle(cx)));
        Some(
            action_bar()
                .child(
                    div()
                        .id("space-picked")
                        .a11y_live(gpui::Role::Status, text.clone())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_size(theme::fs_13())
                        .child(div().font_weight(theme::FW_STRONG).child(text))
                        .when(cloud, |d| {
                            d.child(
                                div()
                                    .text_size(theme::fs_12())
                                    .text_color(theme::danger())
                                    .child(t!("space.cloud").into_owned()),
                            )
                        }),
                )
                .map(|d| {
                    if self.asking {
                        d.child(
                            Button::new("space-cancel", t!("confirm.cancel").into_owned())
                                .key_stop()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.asking = false;
                                    cx.notify();
                                })),
                        )
                    } else {
                        d.child(self.pick_all_button(cx))
                    }
                })
                .child(go)
                .into_any_element(),
        )
    }

    fn pick_all_button(&self, cx: &mut Context<Self>) -> Button {
        let label = if self.tab == Tab::Duplicates {
            t!("space.pick_copies")
        } else {
            t!("space.all")
        };
        Button::new("space-all", label.into_owned())
            .key_stop()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_all(cx)))
    }

    fn render_scanned(
        &self,
        scanned: &Scanned,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        crate::keynav::set_view(None);
        let high = window.viewport_size().height;
        div()
            .size_full()
            .p(theme::s_20())
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(self.render_summary(scanned, cx))
            .child(self.render_tabs(cx))
            .children(self.tab.note().map(small))
            .when(self.tab == Tab::Folders, |d| {
                d.child(Self::render_trail(scanned, cx))
            })
            .children(self.render_map(scanned, high, high * 0.36, cx))
            // Over the list: what can be done with it is seen before going through it.
            .children(self.render_bar(cx))
            .child(self.render_list(scanned, window, cx))
            .into_any_element()
    }
}

impl Render for SpacePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        let body = match &self.stage {
            Stage::Start => self.render_start(cx),
            Stage::Scanning(progress, shown) => self.render_scanning(progress, shown, window, cx),
            Stage::Done(scanned) => self.render_scanned(scanned, window, cx),
        };
        div()
            .id("space")
            .a11y(gpui::Role::Group, t!("space.title"))
            .key_context("SpacePage")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                let m = &e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "escape" if this.asking => {
                        this.asking = false;
                        cx.notify();
                    }
                    "escape" => cx.emit(SpaceEvent::Close),
                    "backspace" if !m.modified() => this.up(cx),
                    "tab" if !(m.control || m.alt || m.platform) => {
                        if m.shift {
                            crate::keynav::prev(window, cx);
                        } else {
                            crate::keynav::next(window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(body)
    }
}
