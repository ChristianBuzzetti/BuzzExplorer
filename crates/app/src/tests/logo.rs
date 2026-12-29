// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The logo at the top of the sidebar, Boberto at its foot, and where they are chosen; and the
//! palette, which has the window for itself.
#![cfg(windows)]

use arke_core::entry::{Entry, EntryKind};
use arke_core::fake::FakeFs;
use gpui::{TestAppContext, VisualTestContext, px, size};

use super::kit::drawn;
use super::{click_drawn, setup_workspace};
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
