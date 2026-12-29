// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Studio's tab of the wheel Shift opens in a drag: its skins, its color, and one to try
//! them on.

use super::{
    AnyElement, App, Background, Checkbox, Choice, ClickEvent, Context, Free, LogoRow, Pixels,
    Settings, Shown, Studio, Window, canvas, div, heading, named, note, px, set, setting, theme,
};
use gpui::prelude::*;

use crate::explorer::wheel::{self, Demo, skin::Look};
use crate::settings::WheelSkin;

const SKINS: [(WheelSkin, &str, &str); 18] = [
    (WheelSkin::Classic, "Clásica", "Classic"),
    (WheelSkin::Halo, "Halo", "Halo"),
    (WheelSkin::Prism, "Prisma", "Prism"),
    (WheelSkin::Orbit, "Órbita", "Orbit"),
    (WheelSkin::Hologram, "Holograma", "Hologram"),
    (WheelSkin::Silk, "Seda", "Silk"),
    (WheelSkin::Relief, "Relieve", "Relief"),
    (WheelSkin::Glass, "Cristal", "Glass"),
    (WheelSkin::Neon, "Neón", "Neon"),
    (WheelSkin::Aurora, "Aurora", "Aurora"),
    (WheelSkin::Radar, "Radar", "Radar"),
    (WheelSkin::Bubbles, "Burbujas", "Bubbles"),
    (WheelSkin::Petals, "Pétalos", "Petals"),
    (WheelSkin::Line, "Línea", "Line"),
    (WheelSkin::Vinyl, "Vinilo", "Vinyl"),
    (WheelSkin::Gem, "Gema", "Gem"),
    (WheelSkin::Dial, "Reloj", "Dial"),
    (WheelSkin::Rainbow, "Arcoíris", "Rainbow"),
];
const COLORS: [u32; 7] = [
    0xa7_8bfa, 0x22_d3ee, 0x10_b981, 0xf5_9e0b, 0xf4_3f5e, 0xed_204d, 0x5c_73f4,
];

impl Studio {
    pub(super) fn wheel(
        &self,
        s: &Settings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let skins = SKINS
            .iter()
            .map(|&(skin, es, en)| {
                let look = Look::new(skin, s.wheel_color);
                let art = wheel::sample(look, theme::scaled_px(76.)).into_any_element();
                Choice {
                    name: named(es, en).into_owned(),
                    help: String::new(),
                    picked: s.wheel_skin == skin,
                    face: Shown::Picture(f32::from(theme::scaled_px(84.)), art),
                    pick: setting(move |st| st.wheel_skin = skin),
                }
            })
            .collect();
        let on = s.drag_wheel;
        vec![
            theme::type_page_section(div())
                .child(t!("studio.wheel").into_owned())
                .into_any_element(),
            note(t!("studio.wheel_desc")),
            Checkbox::new("studio-wheel-on", t!("settings.wheel").into_owned(), on)
                .key_stop()
                .on_toggle(|on, _, cx| set(cx, |st| st.drag_wheel = on))
                .into_any_element(),
            heading(t!("studio.skins")),
            self.choose("studio-skins", t!("studio.skins"), 4, skins, window, cx),
            self.logo_color(
                LogoRow {
                    id: "studio-wheel-color",
                    name: t!("studio.color"),
                    free: Free::Wheel,
                    own: Background::from(theme::signal()),
                    auto: false,
                    colors: &COLORS,
                    now: s.wheel_color,
                    apply: |st, color| st.wheel_color = color,
                },
                window,
                cx,
            ),
        ]
    }

    pub(super) fn wheel_stage(&self, s: &Settings, cx: &mut Context<Self>) -> AnyElement {
        let pane = self.stage.get();
        let room = (pane.width - theme::s_24() * 2.).min(pane.height - theme::scaled_px(96.));
        let side = Demo::side().min(room).max(px(60.));
        let demo = self.demo.borrow().draw(Look::of(s), side);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::s_24())
            .child(
                div()
                    .id("studio-wheel")
                    .debug_selector(|| "studio-wheel".to_owned())
                    .relative()
                    .cursor_pointer()
                    .child(demo)
                    .child(self.watch_wheel(side, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.demo.borrow_mut().turn();
                        this.redraw_stage(cx);
                    })),
            )
            .child(
                div()
                    .text_size(theme::fs_13())
                    .text_color(theme::text_muted())
                    .child(t!("studio.wheel_try").into_owned()),
            )
            .into_any_element()
    }

    /// Has the wheel on the stage follow the pointer.
    fn watch_wheel(&self, side: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (demo, this) = (std::rc::Rc::clone(&self.demo), cx.entity().downgrade());
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _, cx: &mut App| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let at = bounds
                        .contains(&e.position)
                        .then(|| e.position - bounds.origin);
                    if demo.borrow_mut().point(at, side) {
                        let _ = this.update(cx, Self::redraw_stage);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
