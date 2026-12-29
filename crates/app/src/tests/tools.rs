// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! An HTML file shown as the page it is, the files that are the same (`space.rs`), renaming many
//! (`rename_page.rs`) and keeping Downloads tidy (`tidy.rs`).
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use arke_core::entry::{Entry, EntryKind};
use arke_core::fake::FakeFs;
use arke_core::tidy::{Rule, What};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};

use super::kit::{bounds, click_and_settle, drawn, key, refresh, show_preview_pane, wait};
use super::{
    FakeListener, FakeShell, FileOp, apply_to_fake_fs, file, setup_workspace_with, shown_page,
};
use crate::shell::{KnownFolder, Place, PlaceKind};
use crate::tidy::TidyStore;
use crate::workspace::Workspace;

fn old(name: &str, bytes: u64) -> Entry {
    let at = SystemTime::UNIX_EPOCH + Duration::from_hours(24 * 900);
    Entry::new(name, EntryKind::File, bytes, Some(at), 0)
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    fs: &Arc<FakeFs>,
    shell: &Arc<FakeShell>,
    dir: &str,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (ws, cx) = setup_workspace_with(
        cx,
        Arc::<FakeFs>::clone(fs),
        Arc::<FakeShell>::clone(shell),
        dir,
    );
    cx.simulate_resize(size(px(1400.), px(1000.)));
    refresh(cx);
    (ws, cx)
}

// ───────────────────────── HTML ─────────────────────────

fn html_window(
    cx: &mut TestAppContext,
    page: Option<u32>,
) -> (Arc<FakeShell>, &mut VisualTestContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    *shell.html_page.lock() = page;
    let body = b"<h1>Hi</h1>".to_vec();
    fs.insert_dir(
        r"C:\w",
        vec![file("a.html", body.len() as u64), file("b.txt", 2)],
    );
    fs.set_content(r"C:\w\a.html", body);
    fs.set_content(r"C:\w\b.txt", b"b!".to_vec());
    let (_ws, cx) = window(cx, &fs, &shell, r"C:\w");
    show_preview_pane(cx);
    key(cx, "down");
    wait(cx, "the preview", |cx| {
        refresh(cx);
        drawn(cx, "preview-html") || drawn(cx, "pane-text")
    });
    (shell, cx)
}

/// The page shows by itself, the switch goes to the code and back, and the choice stays for the
/// next one; other files have no switch.
#[gpui::test]
fn an_html_file_is_its_page_until_its_code_is_asked_for(cx: &mut TestAppContext) {
    let (shell, cx) = html_window(cx, Some(30));
    wait(cx, "the page", |cx| {
        refresh(cx);
        drawn(cx, "preview-html")
    });
    assert_eq!(shell.html_drawn.lock()[0].0, Path::new(r"C:\w\a.html"));
    click_and_settle(cx, "preview-html-code");
    refresh(cx);
    assert!(drawn(cx, "pane-text") && !drawn(cx, "preview-html"));
    click_and_settle(cx, "preview-html-page");
    refresh(cx);
    assert!(drawn(cx, "preview-html"));
    assert_eq!(shell.html_drawn.lock().len(), 1, "it was there already");
    // Quick Look is wider: the same switch, a page of its own width.
    key(cx, "space");
    wait(cx, "the page for Quick Look", |cx| {
        refresh(cx);
        shell.html_drawn.lock().len() == 2
    });
    let widths: Vec<f32> = shell.html_drawn.lock().iter().map(|d| d.1).collect();
    assert!(widths[1] > widths[0], "{widths:?}");
    key(cx, "space");
    key(cx, "down");
    wait(cx, "the text file", |cx| {
        refresh(cx);
        drawn(cx, "pane-text")
    });
    assert!(!drawn(cx, "preview-html-code"));
}

#[gpui::test]
fn a_page_that_cant_be_drawn_shows_its_code(cx: &mut TestAppContext) {
    let (shell, cx) = html_window(cx, None);
    wait(cx, "the code", |cx| {
        refresh(cx);
        !shell.html_drawn.lock().is_empty() && drawn(cx, "pane-text")
    });
    refresh(cx);
    assert!(!drawn(cx, "preview-html-page"), "there is no page to go to");
    assert_eq!(shell.html_drawn.lock().len(), 1, "it is asked for once");
}

/// The pane's buttons and Ctrl+wheel make the page larger, drawn again as sharp; the button beside
/// them gives it the whole window.
#[gpui::test]
fn a_page_is_made_larger_and_given_the_window(cx: &mut TestAppContext) {
    let (shell, cx) = html_window(cx, Some(30));
    let last = |shell: &FakeShell| shell.html_drawn.lock().last().map_or(0., |d| d.2);
    wait(cx, "the page", |cx| {
        refresh(cx);
        drawn(cx, "preview-html")
    });
    assert!((last(&shell) - 1.).abs() < 0.01);
    click_and_settle(cx, "pane-zoom-in");
    wait(cx, "the larger page", |cx| {
        cx.executor().advance_clock(Duration::from_millis(400));
        refresh(cx);
        last(&shell) > 1.05
    });
    click_and_settle(cx, "pane-expand");
    refresh(cx);
    let window = bounds(cx, "ql-stage").size.width;
    assert!(window > px(1300.), "{window:?}");
    click_and_settle(cx, "ql-full");
    refresh(cx);
    assert!(bounds(cx, "ql-stage").size.width < window);
}

// ───────────────────────── Text ─────────────────────────

/// The text of what is selected goes to the clipboard; a picture's is the system's to read.
#[gpui::test]
fn the_text_of_files_is_copied(cx: &mut TestAppContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    fs.insert_dir(
        r"C:\w",
        vec![file("a.png", 3), file("b.html", 20), file("c.exe", 3)],
    );
    fs.set_content(r"C:\w\b.html", b"<p>Hello <b>you</b></p>".to_vec());
    let (_ws, cx) = window(cx, &fs, &shell, r"C:\w");
    key(cx, "down");
    cx.dispatch_action(crate::explorer::ExtractText);
    wait(cx, "the picture's text", |cx| {
        refresh(cx);
        shell.clipboard_text.lock().as_deref() == Some("seen in a.png")
    });
    *shell.clipboard_text.lock() = None;
    key(cx, "down");
    key(cx, "down");
    cx.dispatch_action(crate::explorer::ExtractText);
    refresh(cx);
    assert_eq!(*shell.clipboard_text.lock(), None, "a program has none");
}

// ───────────────────────── The wheel's button ─────────────────────────

/// Held and moved it scrolls, faster the farther it goes, until let go. A folder too short to
/// scroll keeps the click for a new tab.
#[gpui::test]
fn the_middle_button_scrolls_a_long_folder(cx: &mut TestAppContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    let many = (0..500).map(|n| file(&format!("f{n:03}.txt"), 1)).collect();
    fs.insert_dir(r"C:\w", many);
    let (ws, cx) = window(cx, &fs, &shell, r"C:\w");
    let top = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = ws.read(cx).active_view().clone();
            view.read(cx).list_scroll_for_test().y
        })
    };
    assert_eq!(top(cx), px(0.));
    let from = gpui::point(px(700.), px(400.));
    cx.simulate_mouse_down(from, gpui::MouseButton::Middle, gpui::Modifiers::default());
    let to = from + gpui::point(px(0.), px(200.));
    cx.simulate_mouse_move(to, gpui::MouseButton::Middle, gpui::Modifiers::default());
    for _ in 0..30 {
        cx.executor().advance_clock(Duration::from_millis(16));
        std::thread::sleep(Duration::from_millis(5));
        refresh(cx);
    }
    let there = top(cx);
    assert!(there < px(-20.), "{there:?}");
    cx.simulate_mouse_up(to, gpui::MouseButton::Middle, gpui::Modifiers::default());
    refresh(cx);
    let stopped = top(cx);
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(16));
        std::thread::sleep(Duration::from_millis(5));
        refresh(cx);
    }
    assert_eq!(top(cx), stopped);
}

// ───────────────────────── Voice ─────────────────────────

/// What is said is done, once it is heard well enough, and what is shown can be said by name. The
/// microphone opens with the button only, and is let go with the panel.
#[gpui::test]
fn what_is_said_is_done(cx: &mut TestAppContext) {
    use crate::shell::{Heard, SpeechEnd};
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    *shell.hears.lock() = vec!["en-US".to_owned()];
    fs.insert_dir(
        r"C:\w",
        vec![
            Entry::new("My_Trip", EntryKind::Dir, 0, None, 0),
            file("letter.txt", 2),
            file("photo.txt", 2),
        ],
    );
    fs.insert_dir(r"C:\w\My_Trip", vec![file("beach.txt", 1)]);
    let (ws, cx) = window(cx, &fs, &shell, r"C:\w");
    cx.dispatch_action(crate::workspace::ToggleVoice);
    refresh(cx);
    assert!(shell.listener.lock().is_none(), "not before it is asked to");
    click_and_settle(cx, "voice-start");
    wait(cx, "the microphone", |cx| {
        refresh(cx);
        shell.listener.lock().is_some()
    });
    let FakeListener {
        language,
        phrases,
        later,
        heard,
    } = shell.listener.lock().take().unwrap();
    assert_eq!(language, "en-US");
    for said in ["go back", "open my trip", "select letter", "find photos"] {
        assert!(phrases.iter().any(|p| p == said), "{said}: {phrases:?}");
    }
    heard(Heard::Ready);
    let say = |cx: &mut VisualTestContext, text: &str, sure| {
        heard(Heard::Said {
            text: text.to_owned(),
            sure,
        });
        refresh(cx);
        refresh(cx);
    };
    let selected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let view = ws.read(cx).active_view().clone();
            super::selected_names(view.read(cx))
        })
    };
    say(cx, "select letter", false);
    assert!(selected(cx).is_empty(), "not sure of it");
    say(cx, "select letter", true);
    assert_eq!(selected(cx), ["letter.txt"]);
    say(cx, "open photo", true);
    assert_eq!(selected(cx), ["photo.txt"]);
    assert!(drawn(cx, "ql-stage"));
    assert!(shell.opened.lock().is_empty(), "shown, not opened");
    say(cx, "close preview", true);
    say(cx, "open my trip", true);
    wait(cx, "the folder", |cx| {
        refresh(cx);
        cx.executor().advance_clock(Duration::from_millis(200));
        shown_page(cx).is_none() && !later.is_empty()
    });
    let now = later.drain().last().unwrap();
    assert!(now.iter().any(|p| p == "select beach"), "{now:?}");
    assert!(!now.iter().any(|p| p == "select letter"));
    say(cx, "go back", true);
    wait(cx, "the folder before", |cx| {
        refresh(cx);
        cx.executor().advance_clock(Duration::from_millis(200));
        !later.is_empty()
    });
    assert!(!later.is_disconnected());
    say(cx, "stop listening", true);
    assert!(later.is_disconnected(), "the microphone is let go");
    // Told why it ended by itself.
    click_and_settle(cx, "voice-start");
    wait(cx, "the microphone again", |cx| {
        refresh(cx);
        shell.listener.lock().is_some()
    });
    let again = shell.listener.lock().take().unwrap();
    (again.heard)(Heard::Ended(SpeechEnd::Denied));
    refresh(cx);
    assert!(drawn(cx, "voice-settings"));
    cx.dispatch_action(crate::workspace::ToggleVoice);
    refresh(cx);
    assert!(again.later.is_disconnected());
}

// ───────────────────────── Duplicates ─────────────────────────

/// One card, and one command, go straight to them.
#[gpui::test]
fn the_files_that_are_the_same_have_a_way_of_their_own(cx: &mut TestAppContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    fs.insert_dir(r"C:\w", vec![old("a.jpg", 5)]);
    fs.insert_dir(
        crate::workspace::home(),
        vec![old("x.jpg", 200 * 1024), old("y.jpg", 200 * 1024)],
    );
    for name in ["x.jpg", "y.jpg"] {
        fs.set_content(crate::workspace::home().join(name), vec![1; 200 * 1024]);
    }
    let (_ws, cx) = window(cx, &fs, &shell, r"C:\w");
    cx.dispatch_action(crate::workspace::OpenSpace);
    refresh(cx);
    assert!(drawn(cx, "space-copies"));
    cx.dispatch_action(crate::workspace::FindDuplicates);
    wait(cx, "the copies", |cx| {
        cx.executor().advance_clock(Duration::from_millis(300));
        refresh(cx);
        drawn(cx, "space-file-1")
    });
}

/// Of the files that are the same all but one can be picked, and what goes is looked at again
/// first.
#[gpui::test]
fn one_of_the_files_that_are_the_same_always_stays(cx: &mut TestAppContext) {
    const SIZE: u64 = 200 * 1024;
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    fs.insert_dir(
        r"C:\w",
        vec![
            old("a.jpg", SIZE),
            old("copy of a.jpg", SIZE),
            old("z.jpg", SIZE),
        ],
    );
    for (name, fill) in [("a.jpg", 1), ("copy of a.jpg", 1), ("z.jpg", 2)] {
        fs.set_content(Path::new(r"C:\w").join(name), vec![fill; 200 * 1024]);
    }
    apply_to_fake_fs(&fs, &shell);
    let (_ws, cx) = window(cx, &fs, &shell, r"C:\w");
    cx.dispatch_action(crate::workspace::OpenSpace);
    refresh(cx);
    let last = (0..20)
        .take_while(|ix| drawn(cx, &format!("space-place-{ix}")))
        .last()
        .unwrap();
    click_and_settle(cx, &format!("space-place-{last}"));
    wait(cx, "the scan", |cx| {
        refresh(cx);
        drawn(cx, "space-list")
    });
    click_and_settle(cx, "space-tab-3");
    wait(cx, "the copies", |cx| {
        cx.executor().advance_clock(Duration::from_millis(300));
        refresh(cx);
        drawn(cx, "space-file-1")
    });
    assert!(!drawn(cx, "space-file-2"), "z is one of a kind");
    click_and_settle(cx, "space-file-0");
    click_and_settle(cx, "space-file-1");
    click_and_settle(cx, "space-recycle");
    click_and_settle(cx, "space-recycle");
    wait(cx, "the operation", |_| !shell.ops.lock().is_empty());
    let ops = shell.ops.lock().clone();
    assert!(
        matches!(&ops[..], [FileOp::Delete { paths, recycle: true, .. }]
            if paths == &[Path::new(r"C:\w\a.jpg")]),
        "the second one stays: {ops:?}"
    );
    wait(cx, "an empty list", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        refresh(cx);
        !drawn(cx, "space-file-0")
    });
}

// ───────────────────────── Renaming many ─────────────────────────

/// Nothing is renamed while a name is wrong; then all go at once, from the folder they are in.
#[gpui::test]
fn many_are_renamed_by_rules(cx: &mut TestAppContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    fs.insert_dir(r"C:\w", vec![file("a.txt", 1), file("b.txt", 1)]);
    apply_to_fake_fs(&fs, &shell);
    let (_ws, cx) = window(cx, &fs, &shell, r"C:\w");
    key(cx, "down");
    cx.dispatch_action(crate::workspace::RenameMany);
    refresh(cx);
    assert_eq!(shown_page(cx), None, "one item has a box of its own");
    key(cx, "ctrl-a");
    cx.dispatch_action(crate::workspace::RenameMany);
    refresh(cx);
    assert_eq!(shown_page(cx), Some(t!("rename_many.title").into_owned()));
    assert!(drawn(cx, "rename-row-1"));
    // The first box is the name for all.
    key(cx, "tab");
    cx.simulate_input("trip");
    wait(cx, "the folder's names", |cx| {
        refresh(cx);
        drawn(cx, "rename-row-1")
    });
    click_and_settle(cx, "rename-apply");
    assert!(shell.ops.lock().is_empty(), "both would be trip.txt");
    click_and_settle(cx, "rename-number-2");
    click_and_settle(cx, "rename-apply");
    wait(cx, "the operation", |_| !shell.ops.lock().is_empty());
    let ops = shell.ops.lock().clone();
    let wanted = vec![
        (PathBuf::from(r"C:\w\a.txt"), "trip 01.txt".to_owned()),
        (PathBuf::from(r"C:\w\b.txt"), "trip 02.txt".to_owned()),
    ];
    assert_eq!(ops, [FileOp::RenameMany { items: wanted }]);
    refresh(cx);
    assert_eq!(shown_page(cx), None, "the folder is back");
}

// ───────────────────────── Downloads ─────────────────────────

const DOWN: &str = r"C:\w";

/// A folder with two pictures and a text; the pictures' folder has one of the same name.
fn downloads(cx: &mut TestAppContext) -> (Arc<FakeFs>, Arc<FakeShell>, &mut VisualTestContext) {
    let (fs, shell) = (FakeFs::new(), Arc::new(FakeShell::default()));
    fs.insert_dir(
        DOWN,
        vec![
            Entry::new("pics", EntryKind::Dir, 0, None, 0),
            old("a.png", 5),
            old("b.png", 5),
            old("c.txt", 5),
        ],
    );
    fs.insert_dir(r"C:\w\pics", vec![old("a.png", 7)]);
    *shell.disk.lock() = Some(Arc::clone(&fs));
    let kind = PlaceKind::Folder(KnownFolder::Downloads);
    shell.extra_places.lock().push(Place {
        label: "Downloads".into(),
        path: DOWN.into(),
        kind,
    });
    let (ws, cx) = window(cx, &fs, &shell, DOWN);
    wait(cx, "the places", |cx| {
        let view = ws.update(cx, |ws, _| ws.active_view().clone());
        view.update(cx, |v, _| v.places().iter().any(|p| p.kind == kind))
    });
    cx.dispatch_action(crate::workspace::OpenTidy);
    refresh(cx);
    assert_eq!(shown_page(cx), Some(t!("tidy.title").into_owned()));
    (fs, shell, cx)
}

fn rule(cx: &mut VisualTestContext, auto: bool) {
    cx.update(|_, cx| {
        TidyStore::global(cx).update(cx, |store, cx| {
            store.change(
                |state| {
                    state.folder = DOWN.into();
                    state.auto = auto;
                    state.rules = vec![Rule {
                        on: true,
                        kinds: vec![What::Images],
                        to: r"C:\w\pics".into(),
                        ..Rule::default()
                    }];
                },
                cx,
            );
        });
    });
    refresh(cx);
}

fn moved(cx: &mut VisualTestContext) -> Vec<(PathBuf, PathBuf)> {
    cx.update(|_, cx| {
        let store = TidyStore::global(cx);
        let moved = &store.read(cx).state().moved;
        let mut moved: Vec<_> = moved
            .iter()
            .map(|m| (m.from.clone(), m.to.clone()))
            .collect();
        moved.sort();
        moved
    })
}

fn there(fs: &FakeFs, path: &str) -> bool {
    use arke_core::Fs as _;
    std::thread::scope(|on| {
        on.spawn(|| fs.stat(Path::new(path)).is_ok())
            .join()
            .unwrap()
    })
}

/// The user's own case: `.txt` has no rule, and is given to the rule of a folder; the box takes
/// others as they are typed.
#[gpui::test]
fn an_extension_is_given_to_a_folder(cx: &mut TestAppContext) {
    let (_fs, _shell, cx) = downloads(cx);
    rule(cx, false);
    let exts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| TidyStore::global(cx).read(cx).state().rules[0].exts.clone())
    };
    // No rule is for it.
    wait(cx, "the extension", |cx| {
        refresh(cx);
        drawn(cx, "tidy-loose-txt")
    });
    assert!(!drawn(cx, "tidy-loose-png"));
    click_and_settle(cx, "tidy-loose-txt");
    refresh(cx);
    click_and_settle(cx, "tidy-give-0");
    refresh(cx);
    assert_eq!(exts(cx), ["txt"]);
    assert!(!drawn(cx, "tidy-loose-txt"));
    let at = bounds(cx, "tidy-exts-0");
    super::kit::click_at_and_settle(cx, at.center());
    key(cx, "end");
    cx.simulate_input(", .json;csv");
    refresh(cx);
    assert_eq!(exts(cx), ["txt", "json", "csv"]);
    // Two types in one rule.
    click_and_settle(cx, "tidy-what-0-1");
    refresh(cx);
    let kinds = cx.update(|_, cx| TidyStore::global(cx).read(cx).state().rules[0].kinds.len());
    assert!(kinds == 2 || kinds == 0, "{kinds}");
}

/// Left alone, the clock on and the rules off by default: nothing moves by itself.
#[gpui::test]
fn nothing_is_tidied_until_the_user_turns_it_on(cx: &mut TestAppContext) {
    let (fs, shell, cx) = downloads(cx);
    rule(cx, false);
    cx.executor().advance_clock(Duration::from_mins(30));
    refresh(cx);
    assert!(shell.settled.lock().is_empty() && there(&fs, r"C:\w\a.png"));
}

/// By themselves the rules move the files, never onto another; one put back stays put.
#[gpui::test]
fn the_rules_run_by_themselves_and_leave_what_was_put_back(cx: &mut TestAppContext) {
    let (fs, _shell, cx) = downloads(cx);
    rule(cx, true);
    wait(cx, "the files to move", |cx| {
        cx.executor().advance_clock(Duration::from_secs(30));
        refresh(cx);
        moved(cx).len() == 2
    });
    let to = |name: &str| Path::new(r"C:\w\pics").join(name);
    assert_eq!(
        moved(cx),
        [
            (r"C:\w\a.png".into(), to("a (2).png")),
            (r"C:\w\b.png".into(), to("b.png"))
        ]
    );
    assert!(there(&fs, r"C:\w\c.txt") && there(&fs, r"C:\w\pics\a.png"));
    cx.update(|_, cx| {
        TidyStore::global(cx).update(cx, |store, cx| {
            let state = store.state();
            let one = state.moved.iter().find(|m| m.from.ends_with("b.png"));
            let one = one.unwrap().clone();
            store.put_back(one, cx);
        });
    });
    wait(cx, "it to be back", |cx| {
        refresh(cx);
        moved(cx).len() == 1
    });
    assert!(there(&fs, r"C:\w\b.png"));
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_mins(3));
        refresh(cx);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(there(&fs, r"C:\w\b.png"), "it isn't moved again");
}

/// Rules turned on for one folder don't run on another: Downloads moved, or the file came from
/// another computer.
#[gpui::test]
fn another_folder_is_left_alone_until_the_rules_are_turned_on_again(cx: &mut TestAppContext) {
    let (fs, _shell, cx) = downloads(cx);
    rule(cx, true);
    let auto = |cx: &mut VisualTestContext, folder: &str| {
        cx.update(|_, cx| {
            TidyStore::global(cx).update(cx, |store, cx| {
                store.keep_tidy(Path::new(folder), cx);
                store.state().auto
            })
        })
    };
    assert!(auto(cx, DOWN), "the same folder");
    assert!(!auto(cx, r"C:\other"));
    assert!(!auto(cx, DOWN), "it isn't turned on by itself");
    for _ in 0..5 {
        cx.executor().advance_clock(Duration::from_mins(3));
        refresh(cx);
    }
    assert!(there(&fs, r"C:\w\a.png"));
}
