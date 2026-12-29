// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Studio's tab of the pointer, with the choices `BuzzAgent`'s has: its shape, color and
//! size, seen large on a light and a dark ground, and a place to try it.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{RenderImage, prelude::*};

use super::{
    AnyElement, App, Background, Checkbox, Choice, ClickEvent, Context, Free, LogoColor, LogoRow,
    Settings, Shown, Studio, Window, div, heading, img, named, note, set, setting, theme,
};
use crate::a11y::A11yExt as _;
use crate::cursor::{Kind, Look, picture};
use crate::settings::{PointerShape, PointerSize};

const SHAPES: [(PointerShape, &str, &str); 4] = [
    (PointerShape::System, "Sistema", "System"),
    (PointerShape::Arrow, "Clásico", "Classic"),
    (PointerShape::Tip, "Punta", "Tip"),
    (PointerShape::Ring, "Anillo", "Ring"),
];
const SIZES: [(PointerSize, &str, &str); 3] = [
    (PointerSize::Small, "Chico", "Small"),
    (PointerSize::Medium, "Mediano", "Medium"),
    (PointerSize::Large, "Grande", "Large"),
];
const KINDS: [(Kind, &str, &str); 6] = [
    (Kind::Normal, "Normal", "Normal"),
    (Kind::Link, "Enlace", "Link"),
    (Kind::Text, "Texto", "Text"),
    (Kind::Grab, "Agarrar", "Grab"),
    (Kind::Grabbing, "Arrastrar", "Drag"),
    (Kind::Columns, "Ajustar", "Resize"),
];
const COLORS: [u32; 8] = [
    0x0e_1015, 0xf4_f4f5, 0x26_84ff, 0x10_b981, 0xf5_9e0b, 0x8b_5cf6, 0xf4_3f5e, 0x22_d3ee,
];
/// What the system's is shown as: its own can't be read, and may be any.
const SYSTEM: Look = Look {
    shape: PointerShape::Arrow,
    color: 0xf4_f4f5,
    edge: false,
};

type Key = (Look, Kind, u32);

/// The pictures shown, by what they are of; the ones nothing shows any more are let go.
#[derive(Default)]
pub(super) struct Pictures {
    kept: HashMap<Key, Arc<RenderImage>>,
}

/// Its color, which the system's hasn't: it is the classic one then.
pub(super) fn color(st: &mut Settings, color: LogoColor) {
    st.pointer.color = color;
    own(st);
}

fn own(st: &mut Settings) {
    if st.pointer.shape == PointerShape::System {
        st.pointer.shape = PointerShape::Arrow;
    }
}

const fn shown(look: Look) -> Look {
    match look.shape {
        PointerShape::System => SYSTEM,
        _ => look,
    }
}

impl Studio {
    /// `look` for `kind`, `side` large.
    fn cursor_picture(
        &self,
        (look, kind): (Look, Kind),
        side: gpui::Pixels,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        /// More than the tab shows at once: the rest are of colors that were passed over.
        const MOST: usize = 64;
        let look = shown(look);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side on the screen"
        )]
        let pixels = (f32::from(side) * window.scale_factor()).round() as u32;
        let key = (look, kind, pixels);
        let mut pictures = self.cursors.borrow_mut();
        if pictures.kept.len() >= MOST && !pictures.kept.contains_key(&key) {
            for (_, gone) in pictures.kept.drain() {
                // Drawn in this frame maybe: it goes once the frame is over.
                cx.defer(move |cx| cx.drop_image(gone, None));
            }
        }
        let image = pictures.kept.get(&key).cloned().or_else(|| {
            let (image, _) = picture(look, kind, pixels, cx)?;
            pictures.kept.insert(key, Arc::clone(&image));
            Some(image)
        });
        div()
            .size(side)
            .flex_none()
            .children(image.map(|image| img(image).size_full()))
            .into_any_element()
    }

    pub(super) fn cursor(
        &self,
        s: &Settings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let pointer = s.pointer;
        let look = Look::of(pointer);
        let system = pointer.shape == PointerShape::System;
        let side = theme::scaled_px(40.);
        let shapes = SHAPES
            .iter()
            .map(|&(shape, es, en)| {
                let art = (Look { shape, ..look }, Kind::Normal);
                Choice {
                    name: named(es, en).into_owned(),
                    help: String::new(),
                    picked: pointer.shape == shape,
                    face: Shown::Picture(
                        f32::from(theme::scaled_px(64.)),
                        self.cursor_picture(art, side, window, cx),
                    ),
                    pick: setting(move |st| st.pointer.shape = shape),
                }
            })
            .collect();
        let sizes = SIZES
            .iter()
            .map(|&(size, es, en)| Choice {
                name: named(es, en).into_owned(),
                help: String::new(),
                picked: !system && pointer.size == size,
                face: Shown::Chip(None),
                pick: setting(move |st| {
                    st.pointer.size = size;
                    own(st);
                }),
            })
            .collect();
        vec![
            theme::type_page_section(div())
                .child(t!("studio.cursor").into_owned())
                .into_any_element(),
            note(t!("studio.cursor_desc")),
            heading(t!("studio.cursor_style")),
            self.choose(
                "cursor-shape",
                t!("studio.cursor_style"),
                4,
                shapes,
                window,
                cx,
            ),
            self.logo_color(
                LogoRow {
                    id: "cursor-color",
                    name: t!("studio.color"),
                    free: Free::Cursor,
                    own: Background::from(theme::signal()),
                    auto: false,
                    colors: &COLORS,
                    now: if system {
                        LogoColor::Auto
                    } else {
                        pointer.color
                    },
                    apply: color,
                },
                window,
                cx,
            ),
            Checkbox::new(
                "cursor-edge",
                t!("studio.cursor_edge").into_owned(),
                pointer.edge && !system,
            )
            .on_toggle(|on, _, cx| {
                set(cx, |st| {
                    st.pointer.edge = on;
                    own(st);
                });
            })
            .into_any_element(),
            heading(t!("studio.cursor_size")),
            self.choose(
                "cursor-size",
                t!("studio.cursor_size"),
                0,
                sizes,
                window,
                cx,
            ),
        ]
    }

    pub(super) fn cursor_stage(
        &self,
        s: &Settings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = Look::of(s.pointer);
        let large = (look, self.cursor_kind);
        let side = theme::scaled_px(112.);
        let grounds = [0xf4_f5f7, 0x13_1518].map(|ground| {
            div()
                .flex_1()
                .h(theme::scaled_px(190.))
                .rounded(theme::r_8())
                .border_1()
                .border_color(theme::line())
                .bg(theme::fixed(ground))
                .flex()
                .items_center()
                .justify_center()
                .child(self.cursor_picture(large, side, window, cx))
                .into_any_element()
        });
        let kinds: Vec<AnyElement> = KINDS
            .iter()
            .enumerate()
            .map(|(ix, &(kind, es, en))| {
                let on = self.cursor_kind == kind;
                let art = self.cursor_picture((look, kind), theme::scaled_px(26.), window, cx);
                let name = named(es, en).into_owned();
                div()
                    .id(("cursor-kind", ix))
                    .debug_selector(move || format!("cursor-kind-{ix}"))
                    .a11y(gpui::Role::Button, name.clone())
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(theme::s_4())
                    .py(theme::s_8())
                    .rounded(theme::r_8())
                    .cursor_pointer()
                    .text_size(theme::fs_12())
                    .bg(if on {
                        theme::signal_wash()
                    } else {
                        theme::wash()
                    })
                    .child(art)
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.cursor_kind = kind;
                        this.redraw_stage(cx);
                    }))
                    .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(theme::s_16())
            .p(theme::s_24())
            .child(div().flex().gap(theme::s_12()).children(grounds))
            .child(div().flex().gap(theme::s_6()).children(kinds))
            .child(trial())
            .into_any_element()
    }
}

/// Something of each kind to pass the pointer over.
fn trial() -> AnyElement {
    let zone = |es, en| {
        div()
            .flex_1()
            .h(theme::scaled_px(52.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::r_8())
            .border_1()
            .border_color(theme::line())
            .bg(theme::card())
            .text_size(theme::fs_13())
            .child(named(es, en).into_owned())
    };
    div()
        .flex()
        .flex_col()
        .gap(theme::s_8())
        .child(heading(t!("studio.cursor_try")))
        .child(
            div()
                .flex()
                .gap(theme::s_8())
                .child(zone("Enlace", "Link").cursor_pointer())
                .child(zone("Texto", "Text").cursor_text())
                .child(
                    zone("Agarrar", "Grab")
                        .id("cursor-try-grab")
                        .cursor_grab()
                        // The hand closes while the button is down.
                        .active(gpui::Styled::cursor_grabbing),
                )
                .child(zone("Ajustar", "Resize").cursor_col_resize()),
        )
        .into_any_element()
}
