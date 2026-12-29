// Copyright (C) 2026 Koimsurai
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The app's mark in the UI: the user's logo at the top of the sidebar, which is drawn
//! (`arke_ui::components::logo`), and the app's own on the About page.
//!
//! The mark is multi-color, so it is a PNG (`cargo run -p genicon` renders it from the SVGs at 2x)
//! rather than an SVG drawn as a one-color mask like the UI icons.

use std::sync::{Arc, LazyLock};

use arke_ui::components::logo;
use gpui::{AnyElement, App, Image, ImageFormat, IntoElement, ParentElement, Styled, div, img};

use crate::settings::{LogoColor, LogoEyes, LogoShape, Settings, SettingsStore};
use crate::theme;

static LARGE: LazyLock<Arc<Image>> =
    LazyLock::new(|| png(include_bytes!("../assets/brand/arke-96.png")));

fn png(bytes: &'static [u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

/// How the user's logo looks: its colors against the theme, and against each other (`BuzzAgent`'s
/// own rules).
pub(crate) fn logo_look(s: &Settings) -> logo::Look {
    let of = |color: LogoColor| match color {
        LogoColor::Auto => None,
        LogoColor::Accent => Some(theme::signal()),
        LogoColor::Color(color) => Some(theme::fixed(color)),
    };
    let head = of(s.logo_head).unwrap_or_else(|| theme::fixed(HEAD));
    // Unless chosen, the eyes are what shows on the head.
    let shows = theme::fixed(if head == theme::fixed(HEAD) {
        EYES
    } else if logo::lightness(head) > 0.62 {
        HEAD
    } else {
        LIGHT
    });
    let own = s.logo_shape.has_face();
    let masked = s.logo_mask.unwrap_or(own);
    let tint = of(s.logo_mask_color).filter(|_| masked);
    let ink = of(s.logo_ink).unwrap_or_else(|| match tint {
        Some(tint) if logo::lightness(tint) > 0.55 => theme::fixed(HEAD),
        Some(_) => theme::fixed(LIGHT),
        None => shows,
    });
    let near = (logo::lightness(ink) - logo::lightness(head)).abs() < 0.22;
    let mouth = of(s.logo_mouth_color).unwrap_or(if near { shows } else { ink });
    let glass = if logo::lightness(ink) < 0.25 {
        LIGHT_GLASS
    } else {
        GLASS
    };
    logo::Look {
        shape: shape(s.logo_shape),
        eyes: eyes(s.logo_eyes),
        head,
        ink,
        mask: masked.then(|| tint.unwrap_or_else(|| theme::fixed(glass))),
        mouth: s.logo_mouth.unwrap_or(own).then_some(mouth),
    }
}

/// The logo's own colors.
pub(crate) const HEAD: u32 = 0x0e_1015;
const EYES: u32 = 0xff_4967;
const LIGHT: u32 = 0xf4_f4f5;
const GLASS: u32 = 0x0c_101a;
const LIGHT_GLASS: u32 = 0xe6_edf6;

pub(crate) const fn shape(shape: LogoShape) -> logo::Shape {
    match shape {
        LogoShape::Hex => logo::Shape::Hex,
        LogoShape::Circle => logo::Shape::Circle,
        LogoShape::Squircle => logo::Shape::Squircle,
        LogoShape::Diamond => logo::Shape::Diamond,
        LogoShape::Ghost => logo::Shape::Ghost,
        LogoShape::Blob => logo::Shape::Blob,
        LogoShape::Pebble => logo::Shape::Pebble,
        LogoShape::Cloud => logo::Shape::Cloud,
        LogoShape::Drop => logo::Shape::Drop,
        LogoShape::Clover => logo::Shape::Clover,
        LogoShape::Flower => logo::Shape::Flower,
        LogoShape::Star => logo::Shape::Star,
        LogoShape::Burst => logo::Shape::Burst,
        LogoShape::Heart => logo::Shape::Heart,
    }
}

pub(crate) const fn eyes(eyes: LogoEyes) -> logo::Eyes {
    match eyes {
        LogoEyes::Pill => logo::Eyes::Pill,
        LogoEyes::Oval => logo::Eyes::Oval,
        LogoEyes::Round => logo::Eyes::Round,
        LogoEyes::Happy => logo::Eyes::Happy,
        LogoEyes::Line => logo::Eyes::Line,
        LogoEyes::Pixel => logo::Eyes::Pixel,
    }
}

/// The user's logo at rest, for the title row of a window without the sidebar's column.
pub(crate) fn sidebar_mark(cx: &App) -> impl IntoElement {
    let look = SettingsStore::try_global(cx).map_or_else(
        || logo_look(&Settings::default()),
        |s| logo_look(&s.read(cx).settings),
    );
    div().flex_none().mr(theme::s_4()).child(logo::logo(
        theme::scaled_px(24.),
        look,
        logo::Face::default(),
    ))
}

/// The mark in a drawn Arke window, `size` wide (the welcome page's pictures).
pub(crate) fn drawn_mark(size: gpui::Pixels) -> impl IntoElement {
    img(LARGE.clone()).size(size).flex_none()
}

/// About page mark, shown next to the app name and version. 62 px: the drawing sits within its
/// canvas with more room around it since it was centered for the taskbar (#1012), and at 56 px it
/// looked smaller than before; 62 gives it the area it had (its box 88×73 of 96 against 93×84).
pub(crate) fn about_mark() -> AnyElement {
    img(LARGE.clone())
        .size(crate::theme::scaled_px(62.))
        .flex_none()
        .into_any_element()
}
