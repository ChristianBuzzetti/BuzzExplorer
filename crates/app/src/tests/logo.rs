// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The logo at the top of the sidebar, Boberto at its foot, and where they are chosen; and the
//! palette, which has the window for itself.
#![cfg(windows)]

use std::sync::Arc;

use arke_core::entry::{Entry, EntryKind};
use arke_core::fake::FakeFs;
use gpui::{TestAppContext, VisualTestContext, px, size};

use super::kit::{drawn, refresh};
use super::{FakeShell, click_drawn, setup_workspace, setup_workspace_services};
use crate::boberto::Boberto;
use crate::settings::{LogoColor, LogoShape, Material, Settings, SettingsStore, Tint};
use crate::workspace::Workspace;
use crate::{redraw, theme};

fn change(cx: &mut VisualTestContext, change: impl FnOnce(&mut Settings)) {
    cx.update(|_, cx| {
        SettingsStore::global(cx).update(cx, |s, cx| s.update(change, cx));
    });
    cx.run_until_parked();
}

fn shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.boberto_shown)
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let fs = FakeFs::new();
    fs.insert_dir(
        r"C:\o",
        vec![Entry::new("a.txt", EntryKind::File, 1, None, 0)],
    );
    let (_ws, cx) = setup_workspace(cx, fs, r"C:\o");
    cx.simulate_resize(size(px(1200.), px(900.)));
    cx.run_until_parked();
    cx
}

/// He is over the bottom row when he is shown and there is room for him, and the line under him
/// opens the Studio on his page; Esc closes it.
#[gpui::test]
fn boberto_opens_the_studio(cx: &mut TestAppContext) {
    let cx = open(cx);
    assert!(!drawn(cx, "boberto"), "off");
    change(cx, |st| st.boberto_shown = true);
    assert!(drawn(cx, "boberto"), "on");
    cx.update(|_, cx| Boberto::shared(cx).update(cx, Boberto::fill_for_test));
    click_drawn(cx, "boberto-label");
    cx.run_until_parked();
    assert!(drawn(cx, "studio-gesture-0"), "his page");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!drawn(cx, "studio-gesture-0"), "closed");
    cx.simulate_resize(size(px(1200.), px(480.)));
    cx.run_until_parked();
    assert!(!drawn(cx, "boberto"), "no room for him");
    assert!(shown(cx), "still chosen");
}

/// The button over him folds him away and brings him back; it stays where he was.
#[gpui::test]
fn boberto_folds(cx: &mut TestAppContext) {
    let cx = open(cx);
    assert!(!drawn(cx, "boberto-fold"), "off");
    change(cx, |st| st.boberto_shown = true);
    assert!(drawn(cx, "boberto-scene"), "he stands there");
    click_drawn(cx, "boberto-fold");
    cx.run_until_parked();
    assert!(!drawn(cx, "boberto-scene"), "folded");
    assert!(drawn(cx, "boberto-fold"), "the way back");
    click_drawn(cx, "boberto-fold");
    cx.run_until_parked();
    assert!(drawn(cx, "boberto-scene"), "back");
}

/// He moves many times a second: his frames draw neither the files nor the sidebar again, and
/// behind the Studio neither do they draw him there.
#[gpui::test]
fn his_frames_draw_only_him(cx: &mut TestAppContext) {
    let cx = open(cx);
    change(cx, |st| st.boberto_shown = true);
    let boberto = cx.update(|_, cx| Boberto::shared(cx));
    let (sidebar, pane) = cx.update(|window, cx| {
        let ws = window.root::<Workspace>().flatten().unwrap();
        let ws = ws.read(cx);
        (ws.sidebar().entity_id(), ws.active_view().entity_id())
    });
    // One more frame settles what the last change drew.
    for _ in 0..2 {
        boberto.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    let drawn_so_far = |sidebar, pane| (redraw::renders(sidebar), redraw::renders(pane));
    let before = drawn_so_far(sidebar, pane);
    for _ in 0..3 {
        boberto.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    assert_eq!(drawn_so_far(sidebar, pane), before);
    assert!(drawn(cx, "boberto-scene"), "still there");
    assert!(drawn(cx, "logo"), "and so is the sidebar");
}

/// Each page and each list of Boberto's draws, with what the engine has.
#[gpui::test]
fn every_page_of_the_studio_draws(cx: &mut TestAppContext) {
    let cx = open(cx);
    cx.update(|_, cx| Boberto::shared(cx).update(cx, Boberto::fill_for_test));
    click_drawn(cx, "logo");
    cx.run_until_parked();
    assert!(drawn(cx, "logo-shape-0"), "the logo's");
    click_drawn(cx, "studio-tab-0");
    cx.run_until_parked();
    assert!(drawn(cx, "studio-accent-0"), "the palette's");
    click_drawn(cx, "studio-tab-2");
    cx.run_until_parked();
    for (part, first) in [
        (1, "studio-material-0"),
        (2, "studio-visor-0"),
        (3, "studio-hat-0"),
        (4, "studio-back-0"),
        (5, "studio-pointer-0"),
        (6, "studio-border-0"),
        (0, "studio-gesture-0"),
    ] {
        let tab: &'static str = Box::leak(format!("studio-parts-{part}").into_boxed_str());
        click_drawn(cx, tab);
        cx.run_until_parked();
        assert!(drawn(cx, first), "{first}");
    }
}

/// What is picked is kept at once, and "Undo changes" is how it was when the Studio opened.
#[gpui::test]
fn the_studio_keeps_and_undoes(cx: &mut TestAppContext) {
    let cx = open(cx);
    change(cx, |st| st.logo_shape = LogoShape::Ghost);
    click_drawn(cx, "logo");
    cx.run_until_parked();
    let shape = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.logo_shape)
    };
    click_drawn(cx, "logo-shape-1");
    cx.run_until_parked();
    assert_eq!(shape(cx), LogoShape::Circle);
    click_drawn(cx, "studio-reset");
    cx.run_until_parked();
    assert_eq!(shape(cx), LogoShape::Ghost, "as it was");
    click_drawn(cx, "studio-new");
    cx.run_until_parked();
    assert_eq!(shape(cx), LogoShape::default(), "as new");
}

/// What was chosen is kept, and what isn't known is the default.
#[test]
fn the_choices_are_kept_as_text() {
    let mut s = Settings {
        logo_shape: LogoShape::Ghost,
        logo_head: LogoColor::Color(0x0010_b981),
        logo_mask: Some(true),
        ..Settings::default()
    };
    s.boberto.insert("k".to_owned(), "v".to_owned());
    let text = serde_json::to_value(&s).unwrap();
    assert_eq!(text["logo_head"], "#10b981");
    let back: Settings = serde_json::from_value(text).unwrap();
    assert_eq!(back.logo_shape, LogoShape::Ghost);
    assert_eq!(back.logo_head, s.logo_head);
    assert_eq!(back.logo_mask, Some(true));
    assert_eq!(back.boberto, s.boberto);
}

/// A tint and a material saved by an older version don't change the palette's colors.
#[gpui::test]
fn the_palette_has_the_window_for_itself(cx: &mut TestAppContext) {
    let cx = open(cx);
    let colors = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            crate::workspace::apply_theme(window, cx);
            assert!(!theme::mica());
            (theme::frame(), theme::paper())
        })
    };
    let own = colors(cx);
    for (tint, material) in [
        (Tint::Color(0x0010_b981), Material::Mica),
        (Tint::Paper, Material::Acrylic),
        (Tint::Accent, Material::MicaAlt),
    ] {
        change(cx, |st| {
            st.tint = tint;
            st.material = material;
        });
        assert_eq!(colors(cx), own, "{tint:?}");
    }
}

/// Settings is as wide as its place drawn anew with the window and kept from the last frame:
/// between the two it jumped with every theme picked.
#[gpui::test]
fn settings_stays_as_wide_as_the_window(cx: &mut TestAppContext) {
    let (ws, cx) = setup_workspace(cx, FakeFs::new(), r"C:\a");
    cx.simulate_resize(size(px(2400.), px(1000.)));
    cx.dispatch_action(crate::workspace::OpenSettings);
    cx.run_until_parked();
    let mut seen = Vec::new();
    for _ in 0..2 {
        ws.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        seen.push(cx.debug_bounds("settings-page").unwrap());
        // Only the page: the window keeps the rest.
        let page = ws.update(cx, |ws, _| ws.settings_panel_for_test()).unwrap();
        page.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        seen.push(cx.debug_bounds("settings-page").unwrap());
    }
    assert!(seen.windows(2).all(|at| at[0] == at[1]), "{seen:?}");
    assert!(seen[0].right() > px(2380.), "{:?}", seen[0]);
}

/// The wheel's skins and the orb: what is picked is kept, "Undo changes" goes back, and one color
/// of the orb changed keeps the other.
#[gpui::test]
fn the_wheel_and_the_orb_are_kept_too(cx: &mut TestAppContext) {
    use crate::settings::{LogoColor, Orb, OrbPalette, WheelSkin};

    let cx = open(cx);
    let kept = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.clone())
    };
    click_drawn(cx, "logo");
    cx.run_until_parked();
    click_drawn(cx, "studio-tab-3");
    cx.run_until_parked();
    assert!(drawn(cx, "studio-wheel") && drawn(cx, "wheel-slice-5"));
    // Those in sight: the last ones are further down.
    for ix in 0..16 {
        let tile: &'static str = Box::leak(format!("studio-skins-{ix}").into_boxed_str());
        click_drawn(cx, tile);
        cx.run_until_parked();
    }
    assert_eq!(kept(cx).wheel_skin, WheelSkin::Gem);
    click_drawn(cx, "studio-reset");
    cx.run_until_parked();
    assert_eq!(kept(cx).wheel_skin, WheelSkin::Classic);
    click_drawn(cx, "studio-tab-4");
    cx.run_until_parked();
    assert!(drawn(cx, "studio-orb"));
    // Glacier.
    click_drawn(cx, "orb-mix-2");
    cx.run_until_parked();
    let orb = kept(cx).orb;
    assert_eq!(
        (orb.design, orb.palette, orb.back, orb.pointer),
        (1, OrbPalette::Ice, 9, 1)
    );
    click_drawn(cx, "studio-reset");
    cx.run_until_parked();
    assert_eq!(kept(cx).orb, Orb::default());
    // What the file has is what it was.
    let own = Orb {
        design: 3,
        main: LogoColor::Color(0x12_3456),
        body: LogoColor::Auto,
        ..Orb::default()
    };
    change(cx, |st| st.orbs = vec![own]);
    let text = serde_json::to_string(&kept(cx)).unwrap();
    let read: crate::settings::Settings = serde_json::from_str(&text).unwrap();
    assert_eq!(read.orbs, [own]);
    let odd = text.replace("\"design\":3", "\"design\":200");
    let read: crate::settings::Settings = serde_json::from_str(&odd).unwrap();
    change(cx, |st| st.orb = read.orbs[0]);
    assert!(drawn(cx, "studio-orb"), "a design there isn't is another");
}

/// The top of the sidebar moves and maximizes the window like the rest of the title row, also in
/// the frames that keep the sidebar as it was drawn: from the first of those on, a double click
/// there did nothing.
#[gpui::test]
fn the_window_is_held_by_the_top_of_the_sidebar(cx: &mut TestAppContext) {
    let (ws, cx) = setup_workspace(cx, FakeFs::new(), r"C:\a");
    cx.simulate_resize(size(px(1400.), px(800.)));
    cx.run_until_parked();
    // Between Refresh and the button that folds the sidebar.
    let free = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            (0..40)
                .map(|x| gpui::point(px(4. * 40. + f32::from(x as u8) * 3.), px(20.)))
                .filter(|&at| window.window_control_at(at) == Some(gpui::WindowControlArea::Drag))
                .count()
        })
    };
    let before = free(cx);
    assert!(before > 0, "drawn for the first time");
    for _ in 0..3 {
        // The window is drawn, and nothing of the sidebar's changed.
        ws.update(cx, |ws, cx| {
            ws.active_view().clone().update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert_eq!(free(cx), before);
    }
}

/// The parts of the strip that can be pressed are no part of the title row that drags the window,
/// or Windows keeps the press and they never get a click; what is around them still drags it.
#[gpui::test]
fn the_strip_takes_its_clicks(cx: &mut TestAppContext) {
    use arke_platform::status::{Playing, Status, Volume};
    use gpui::WindowControlArea::Drag;

    let (_ws, cx) = setup_workspace(cx, FakeFs::new(), r"C:\a");
    cx.simulate_resize(size(px(1600.), px(800.)));
    change(cx, |st| st.status_strip = true);
    cx.run_until_parked();
    let status = Status {
        processor: Some(10),
        memory: Some(50),
        volume: Some(Volume {
            percent: 40,
            muted: false,
        }),
        playing: Some(Playing {
            title: "Song".into(),
            ..Playing::default()
        }),
        ..Status::default()
    };
    let status_now = status.clone();
    cx.update(|_, cx| {
        let feed = crate::workspace::strip::StatusFeed::shared(cx);
        feed.update(cx, |feed, cx| drop(feed.take(status, cx)));
    });
    refresh(cx);
    let area = |cx: &mut VisualTestContext, id: &'static str| {
        let at = cx.debug_bounds(id).expect(id).center();
        cx.update(|window, _| window.window_control_at(at))
    };
    assert_eq!(area(cx, "strip-sound"), None);
    // Louder: how loud shows for a moment, with the picture where it was.
    assert!(cx.debug_bounds("strip-loudness").is_none());
    let right = cx.debug_bounds("strip-sound").expect("the volume").right();
    cx.update(|_, cx| {
        let feed = crate::workspace::strip::StatusFeed::shared(cx);
        feed.update(cx, |feed, cx| {
            let mut louder = status_now.clone();
            louder.volume = Some(Volume {
                percent: 44,
                muted: false,
            });
            drop(feed.take(louder, cx));
        });
    });
    refresh(cx);
    assert!(cx.debug_bounds("strip-loudness").is_some());
    let now = cx.debug_bounds("strip-sound").expect("the volume").right();
    assert!((now - right).abs() < px(1.));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    refresh(cx);
    assert!(cx.debug_bounds("strip-loudness").is_none());
    assert_eq!(area(cx, "strip-network"), None);
    assert_eq!(area(cx, "strip-load"), Some(Drag));
    // Over the song its buttons come, and stay with the pointer on them.
    let song = cx.debug_bounds("strip-song").expect("the song").center();
    cx.simulate_mouse_move(song, None, gpui::Modifiers::none());
    refresh(cx);
    let play = cx.debug_bounds("strip-play").expect("its buttons").center();
    cx.simulate_mouse_move(play, None, gpui::Modifiers::none());
    refresh(cx);
    assert_eq!(area(cx, "strip-play"), None);
    cx.simulate_mouse_move(
        gpui::point(px(300.), px(400.)),
        None,
        gpui::Modifiers::none(),
    );
    refresh(cx);
    assert!(cx.debug_bounds("strip-play").is_none());
}

/// The pointer's tab keeps what is picked, and "Undo changes" goes back to the system's.
#[gpui::test]
fn the_pointer_is_kept(cx: &mut TestAppContext) {
    use crate::settings::{PointerShape, PointerSize};

    let cx = open(cx);
    let kept = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.pointer)
    };
    click_drawn(cx, "logo");
    click_drawn(cx, "studio-tab-5");
    assert_eq!(kept(cx).shape, PointerShape::System);
    cx.run_until_parked();
    click_drawn(cx, "cursor-shape-2");
    cx.run_until_parked();
    click_drawn(cx, "cursor-size-2");
    let now = kept(cx);
    assert_eq!(
        (now.shape, now.size),
        (PointerShape::Tip, PointerSize::Large)
    );
}

/// The voice panel: open over the files, which go on working, until Escape.
#[gpui::test]
fn the_voice_panel_opens_and_closes(cx: &mut TestAppContext) {
    let cx = open(cx);
    assert!(cx.debug_bounds("voice-panel").is_none());
    cx.dispatch_action(crate::workspace::ToggleVoice);
    cx.run_until_parked();
    assert!(cx.debug_bounds("voice-panel").is_some() && cx.debug_bounds("voice-orb").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("voice-panel").is_none());
}

/// The icon's menu is a window of its own: it lists what the user can go to, the arrows and Enter
/// choose, and it goes with what was chosen, or on Escape.
#[gpui::test]
fn the_tray_menu_goes_where_it_is_asked(cx: &mut TestAppContext) {
    use crate::tray::menu::{self, TrayMenu};

    let services = crate::explorer::Services {
        fs: FakeFs::new(),
        shell: Arc::new(FakeShell::default()),
        remotes: crate::remote_shell::test_remotes(),
    };
    let (ws, cx) = setup_workspace_services(cx, services.clone(), r"C:\a".into());
    cx.run_until_parked();
    let menus = |cx: &mut VisualTestContext| -> Vec<gpui::WindowHandle<TrayMenu>> {
        cx.update(|_, cx| {
            let windows = cx.windows().into_iter();
            windows.filter_map(|w| w.downcast()).collect()
        })
    };
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let services = services.clone();
            cx.defer(move |cx| menu::open((1800, 1060), &services, cx));
        });
        cx.run_until_parked();
        let menus = menus(cx);
        assert_eq!(menus.len(), 1, "one at a time");
        VisualTestContext::from_window(menus[0].into(), cx)
    };
    open(cx);
    let mut menu = open(cx);
    assert!(menu.debug_bounds("tray-menu").is_some());
    menu.simulate_keystrokes("escape");
    assert!(menus(cx).is_empty(), "closed");
    // Up from none is the last one, quitting; the pages are over it.
    let mut menu = open(cx);
    menu.simulate_keystrokes("down down up enter");
    assert!(menus(cx).is_empty(), "gone with what was chosen");
    cx.run_until_parked();
    let windows = cx.update(|_, cx| {
        let windows = cx.windows().into_iter();
        windows
            .filter(|w| w.downcast::<Workspace>().is_some())
            .count()
    });
    assert_eq!(windows, 2, "a new window was the first");
    drop(ws);
}
