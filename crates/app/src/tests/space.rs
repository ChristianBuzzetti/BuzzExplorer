// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Space page (`space.rs`), and the scan behind it (`arke_core::space`).
#![cfg(windows)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use arke_core::entry::{Entry, EntryKind};
use arke_core::fake::FakeFs;
use arke_core::space::{Found, Progress, is_program_data, is_system_place, scan, temporary};
use gpui::{TestAppContext, VisualTestContext};

use super::kit::{click_and_settle, drawn, key, refresh, wait};
use super::{FakeShell, FileOp, apply_to_fake_fs, setup_workspace_with, shown_page};

const MB: u64 = 1024 * 1024;

fn at(days: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(days * 24 * 3600)
}

fn file(name: &str, bytes: u64, day: u64) -> Entry {
    Entry::new(name, EntryKind::File, bytes, Some(at(day)), 0)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, None, 0)
}

fn names(found: &[Found]) -> Vec<String> {
    found
        .iter()
        .map(|f| f.path.to_string_lossy().into_owned())
        .collect()
}

fn drive() -> std::sync::Arc<FakeFs> {
    let fs = FakeFs::new();
    fs.insert_dir(
        r"C:\",
        vec![
            dir("Users"),
            dir("Windows"),
            Entry::new("pagefile.sys", EntryKind::File, 900 * MB, Some(at(1)), 0x4),
        ],
    );
    fs.insert_dir(r"C:\Windows", vec![file("big.dll", 800 * MB, 1)]);
    fs.insert_dir(r"C:\Users", vec![dir("me")]);
    fs.insert_dir(
        r"C:\Users\me",
        vec![
            dir("AppData"),
            file("film.mp4", 700 * MB, 10),
            file("new.zip", 50 * MB, 300),
            file("note.txt", 10, 10),
        ],
    );
    fs.insert_dir(r"C:\Users\me\AppData", vec![file("disk.vhdx", 600 * MB, 5)]);
    fs
}

#[test]
fn folders_add_up_and_lists_leave_out_the_systems() {
    let fs = drive();
    let progress = Progress::default();
    let cancel = AtomicBool::new(false);
    let report = scan(&*fs, Path::new(r"C:\"), 0, at(100), &cancel, &progress).unwrap();
    let root = report.folder(0).unwrap();
    assert_eq!(root.bytes, (900 + 800 + 700 + 50 + 600) * MB + 10);
    assert_eq!(root.loose, 900 * MB);
    assert_eq!(root.files, 6);
    assert_eq!(progress.files.load(Ordering::Relaxed), 6);
    let top = report.children(0);
    assert_eq!(report.name(top[0]), "Users", "the biggest first");
    let me = report.children(top[0])[0];
    assert_eq!(report.path(me), Path::new(r"C:\Users\me"));
    assert_eq!(report.parent(me), Some(top[0]));
    assert_eq!(report.folder(me).unwrap().changed, Some(at(300)));
    assert_eq!(
        names(&report.largest),
        [
            r"C:\Users\me\film.mp4",
            r"C:\Users\me\AppData\disk.vhdx",
            r"C:\Users\me\new.zip",
            r"C:\Users\me\note.txt"
        ]
    );
    assert!(report.largest[1].kept && !report.largest[0].kept);
    assert_eq!(names(&report.old), [r"C:\Users\me\film.mp4"]);
    assert_eq!(report.categories.iter().sum::<u64>(), root.bytes);
}

#[test]
fn unreadable_folders_are_an_undercount_and_cancel_ends_it() {
    let fs = drive();
    fs.fail(r"C:\Windows", std::io::ErrorKind::PermissionDenied);
    fs.crash(r"C:\Users\me\AppData");
    let progress = Progress::default();
    let cancel = AtomicBool::new(false);
    let report = scan(&*fs, Path::new(r"C:\"), 0, at(100), &cancel, &progress).unwrap();
    assert!(report.folder(0).unwrap().partial);
    assert_eq!(names(&report.old), [r"C:\Users\me\film.mp4"]);
    cancel.store(true, Ordering::Relaxed);
    assert!(scan(&*fs, Path::new(r"C:\"), 0, at(100), &cancel, &progress).is_none());
}

#[test]
fn only_temporary_things_left_alone_are_offered() {
    let fs = FakeFs::new();
    let tmp = r"C:\Users\me\AppData\Local\Temp";
    fs.insert_dir(
        tmp,
        vec![
            dir("old"),
            dir("used"),
            dir("locked"),
            file("a.tmp", 5, 1),
            file("b.tmp", 9, 200),
        ],
    );
    fs.insert_dir(format!(r"{tmp}\old"), vec![file("x", 50, 2)]);
    fs.insert_dir(
        format!(r"{tmp}\used"),
        vec![file("x", 500, 2), file("y", 1, 200)],
    );
    fs.insert_dir(format!(r"{tmp}\locked"), vec![file("x", 70, 2), dir("in")]);
    fs.fail(
        format!(r"{tmp}\locked\in"),
        std::io::ErrorKind::PermissionDenied,
    );
    let cancel = AtomicBool::new(false);
    let found = temporary(&*fs, Path::new(tmp), 0, at(100), &cancel).unwrap();
    assert_eq!(
        names(&found),
        [format!(r"{tmp}\old"), format!(r"{tmp}\a.tmp")]
    );
    assert!(found[0].is_dir && found[0].bytes == 50);
}

#[test]
fn places_of_the_system_and_of_programs() {
    for path in [r"C:\Windows\x", r"D:\Program Files\a", r"C:\$Recycle.Bin"] {
        assert!(is_system_place(Path::new(path)), "{path}");
    }
    assert!(!is_system_place(Path::new(r"C:\Users\me\Windows")));
    assert!(is_program_data(Path::new(r"C:\Users\me\appdata\Local\x")));
    assert!(!is_program_data(Path::new(r"C:\Users\me\Documents")));
}

/// A file leaves the lists and the folders it was in.
#[test]
fn what_is_gone_is_forgotten() {
    let (progress, cancel) = (Progress::default(), AtomicBool::new(false));
    let mut report = scan(&*drive(), Path::new(r"C:\"), 0, at(100), &cancel, &progress).unwrap();
    let whole = report.folder(0).unwrap().bytes;
    let film = report.old[0].clone();
    report.forget(&film);
    assert!(report.old.is_empty());
    assert!(report.largest.iter().all(|f| f.path != film.path));
    assert_eq!(report.folder(0).unwrap().bytes, whole - film.bytes);
    assert_eq!(report.categories.iter().sum::<u64>(), whole - film.bytes);
}

fn space_window(
    cx: &mut TestAppContext,
) -> (
    std::sync::Arc<FakeFs>,
    std::sync::Arc<FakeShell>,
    &mut VisualTestContext,
) {
    let fs = drive();
    let shell = std::sync::Arc::new(FakeShell::default());
    let (_ws, cx) = setup_workspace_with(
        cx,
        std::sync::Arc::<FakeFs>::clone(&fs),
        std::sync::Arc::<FakeShell>::clone(&shell),
        r"C:\Users\me",
    );
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(900.)));
    refresh(cx);
    cx.dispatch_action(crate::workspace::OpenSpace);
    refresh(cx);
    assert_eq!(shown_page(cx), Some(t!("space.title").into_owned()));
    (fs, shell, cx)
}

/// Scans the folder the window was on: the last of the places offered.
fn scan_here(cx: &mut VisualTestContext) {
    let last = (0..20)
        .take_while(|ix| drawn(cx, &format!("space-place-{ix}")))
        .last()
        .expect("a place to scan");
    click_and_settle(cx, &format!("space-place-{last}"));
    wait(cx, "the scan", |cx| {
        refresh(cx);
        drawn(cx, "space-list")
    });
}

/// Nothing is scanned until asked; a file picked goes to the Recycle Bin only after a second
/// press, and then leaves the list.
#[gpui::test]
fn a_file_goes_to_the_recycle_bin_once_confirmed(cx: &mut TestAppContext) {
    let (fs, shell, cx) = space_window(cx);
    apply_to_fake_fs(&fs, &shell);
    assert!(!drawn(cx, "space-list"));
    scan_here(cx);
    assert!(drawn(cx, "space-folder-0"));
    click_and_settle(cx, "space-tab-2");
    assert!(drawn(cx, "space-file-1") && !drawn(cx, "space-file-2"));
    click_and_settle(cx, "space-file-0");
    click_and_settle(cx, "space-recycle");
    assert!(shell.ops.lock().is_empty(), "it asks first");
    key(cx, "escape");
    assert!(!drawn(cx, "space-cancel") && drawn(cx, "space-list"));
    click_and_settle(cx, "space-recycle");
    click_and_settle(cx, "space-recycle");
    wait(cx, "the operation", |_| !shell.ops.lock().is_empty());
    let ops = shell.ops.lock().clone();
    assert!(
        matches!(&ops[..], [FileOp::Delete { paths, recycle: true, .. }]
            if paths == &[Path::new(r"C:\Users\me\film.mp4")]),
        "{ops:?}"
    );
    wait(cx, "the list without it", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        refresh(cx);
        !drawn(cx, "space-file-1")
    });
}

/// A program's own file is shown but can't be picked, and Escape closes the page.
#[gpui::test]
fn a_programs_file_stays_and_escape_closes(cx: &mut TestAppContext) {
    let (_fs, shell, cx) = space_window(cx);
    scan_here(cx);
    click_and_settle(cx, "space-tab-1");
    assert!(drawn(cx, "space-file-1"));
    click_and_settle(cx, "space-file-1");
    assert!(!drawn(cx, "space-recycle"), "AppData isn't picked");
    click_and_settle(cx, "space-file-0");
    assert!(drawn(cx, "space-recycle"));
    key(cx, "escape");
    assert_eq!(shown_page(cx), None);
    assert!(shell.ops.lock().is_empty());
}

/// The map has a block for each folder, those in it inside; a press on one goes into it. On the
/// files' tabs its blocks are the files, and a press picks one.
#[gpui::test]
fn the_map_goes_into_folders_and_picks_files(cx: &mut TestAppContext) {
    let (_fs, _shell, cx) = space_window(cx);
    scan_here(cx);
    refresh(cx);
    // Its own folder holds more loose files than AppData.
    let loose = cx.debug_bounds("space-block-0-0").unwrap();
    let folder = cx.debug_bounds("space-block-0-1").unwrap();
    let map = cx.debug_bounds("space-map").unwrap();
    assert!(map.contains(&loose.center()) && map.contains(&folder.center()));
    let area = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.size.width) * f32::from(b.size.height);
    let ratio = area(loose) / area(folder);
    assert!((1.1..1.4).contains(&ratio), "750 MB beside 600: {ratio}");
    click_and_settle(cx, "space-block-0-1");
    assert!(drawn(cx, "space-block-1-0"), "in AppData, its files");
    click_and_settle(cx, "space-tab-1");
    refresh(cx);
    click_and_settle(cx, "space-file-block-0");
    assert!(drawn(cx, "space-recycle"), "the film is picked");
}

/// What is shown while it counts has the first folders only, and ends with the same numbers.
#[test]
fn the_picture_so_far_ends_like_the_report() {
    let (fs, progress) = (drive(), Progress::default());
    fs.insert_dir(r"C:\Users\me\AppData\Local", vec![file("x", 5 * MB, 5)]);
    let cancel = AtomicBool::new(false);
    let report = scan(&*fs, Path::new(r"C:\"), 0, at(100), &cancel, &progress).unwrap();
    let sketch = progress.so_far();
    let (whole, known) = (report.folder(0).unwrap(), sketch.folder(0).unwrap());
    assert_eq!((known.bytes, known.loose), (whole.bytes, whole.loose));
    assert_eq!((known.files, known.changed), (whole.files, whole.changed));
    let users = sketch.children(0)[0];
    assert_eq!(sketch.name(users), "Users");
    let me = sketch.children(users)[0];
    assert_eq!(sketch.path(me), Path::new(r"C:\Users\me"));
    assert_eq!(sketch.folder(me).unwrap().bytes, 1355 * MB + 10);
    let data = sketch.children(me)[0];
    assert_eq!(sketch.folder(data).unwrap().bytes, 605 * MB);
    assert_eq!(sketch.folder(data).unwrap().loose, 600 * MB);
    assert!(
        sketch.children(data).is_empty(),
        "Local is a level too deep"
    );
}
