// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Any color of one's own: a square with a hue's shades, whiter to the left and darker to the
//! bottom, and the hues under it beside the color chosen.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Corners, DispatchPhase, Entity, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, RenderOnce, SharedString, Window, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};

use super::swatch::swatch_dot;
use crate::theme;

/// The chosen color is given at most this often while it is dragged: what it changes may be the
/// whole window.
const EVERY: Duration = Duration::from_millis(50);
const KNOB: f32 = 14.;

type OnColor = Rc<dyn Fn(u32, &mut Window, &mut App)>;

/// A hue (0 to 6, once round), how strong and how light it is (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv(f32, f32, f32);

impl Hsv {
    /// `was`: the hue and strength kept where the color has none, black or a gray.
    fn of(color: u32, was: Self) -> Self {
        let part = |shift: u32| ((color >> shift) & 0xff) as f32 / 255.;
        let (r, g, b) = (part(16), part(8), part(0));
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let span = high - low;
        if high <= 0. {
            return Self(was.0, was.1, 0.);
        }
        if span <= 0. {
            return Self(was.0, 0., high);
        }
        let hue = if high <= r {
            ((g - b) / span).rem_euclid(6.)
        } else if high <= g {
            (b - r) / span + 2.
        } else {
            (r - g) / span + 4.
        };
        Self(hue, span / high, high)
    }

    fn color(self) -> u32 {
        let Self(hue, strength, light) = self;
        let part = |n: f32| {
            let k = (n + hue).rem_euclid(6.);
            let v = light - light * strength * k.min(4. - k).clamp(0., 1.);
            (v.clamp(0., 1.) * 255.).round() as u32
        };
        (part(5.) << 16) | (part(3.) << 8) | part(1.)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Shades,
    Hues,
}

struct Picking {
    at: Hsv,
    /// The color last given or got, to tell one chosen elsewhere.
    known: u32,
    held: Option<Part>,
    told: Option<Instant>,
}

/// The square, the hues and the color, as wide as `width` asks (240 at 100% unless told).
#[derive(IntoElement)]
pub struct ColorPicker {
    id: SharedString,
    color: u32,
    width: Pixels,
    pick: OnColor,
}

impl ColorPicker {
    /// At `color`; `pick` gets each one chosen, also while dragging.
    pub fn new(
        id: impl Into<SharedString>,
        color: u32,
        pick: impl Fn(u32, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            color: color & 0x00ff_ffff,
            width: theme::scaled_px(240.),
            pick: Rc::new(pick),
        }
    }

    /// Another width; the square is as high as goes with it.
    #[must_use]
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }
}

/// The part of `bounds` a point is at, 0 to 1 each way.
fn place(at: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
    let away = at - bounds.origin;
    (
        (away.x / bounds.size.width.max(px(1.))).clamp(0., 1.),
        (away.y / bounds.size.height.max(px(1.))).clamp(0., 1.),
    )
}

fn knob(at: Point<Pixels>, color: u32, window: &mut Window) {
    for (side, fill) in [
        (KNOB + 2., theme::fixed(Hsv(0., 0., 0.35).color())),
        (KNOB, theme::fixed(Hsv(0., 0., 1.).color())),
        (KNOB - 5., theme::fixed(color)),
    ] {
        let side = px(side);
        let around = Bounds::new(point(at.x - side / 2., at.y - side / 2.), size(side, side));
        window.paint_quad(gpui::fill(around, fill).corner_radii(side / 2.));
    }
}

fn paint_shades(bounds: Bounds<Pixels>, at: Hsv, window: &mut Window) {
    let across = linear_gradient(
        90.,
        linear_color_stop(theme::fixed(Hsv(0., 0., 1.).color()), 0.),
        linear_color_stop(theme::fixed(Hsv(at.0, 1., 1.).color()), 1.),
    );
    let black = theme::fixed(0);
    let down = linear_gradient(
        180.,
        linear_color_stop(gpui::Rgba { a: 0., ..black }, 0.),
        linear_color_stop(black, 1.),
    );
    window.paint_quad(gpui::fill(bounds, across).corner_radii(theme::r_8()));
    window.paint_quad(gpui::fill(bounds, down).corner_radii(theme::r_8()));
    let spot = point(
        bounds.origin.x + bounds.size.width * at.1,
        bounds.origin.y + bounds.size.height * (1. - at.2),
    );
    knob(spot, at.color(), window);
}

fn paint_hues(bounds: Bounds<Pixels>, at: Hsv, window: &mut Window) {
    let (round, piece) = (bounds.size.height / 2., bounds.size.width / 6.);
    for ix in 0..6_u8 {
        let from = f32::from(ix);
        let fill = linear_gradient(
            90.,
            linear_color_stop(theme::fixed(Hsv(from, 1., 1.).color()), 0.),
            linear_color_stop(theme::fixed(Hsv(from + 1., 1., 1.).color()), 1.),
        );
        let (first, last) = (ix == 0, ix == 5);
        let end = |is: bool| if is { round } else { px(0.) };
        // A little over the next one, so that no line shows between them.
        let over = if last { px(0.) } else { px(1.) };
        let part = Bounds::new(
            point(bounds.origin.x + piece * from, bounds.origin.y),
            size(piece + over, bounds.size.height),
        );
        window.paint_quad(gpui::fill(part, fill).corner_radii(Corners {
            top_left: end(first),
            bottom_left: end(first),
            top_right: end(last),
            bottom_right: end(last),
        }));
    }
    let spot = point(
        bounds.origin.x + bounds.size.width * (at.0 / 6.),
        bounds.origin.y + bounds.size.height / 2.,
    );
    knob(spot, Hsv(at.0, 1., 1.).color(), window);
}

/// Follows the pointer from a press on `part` until it is let go, wherever it goes meanwhile.
fn follow(
    part: Part,
    bounds: Bounds<Pixels>,
    state: &Entity<Picking>,
    pick: &OnColor,
    window: &mut Window,
) {
    let to = {
        let (state, pick) = (state.clone(), Rc::clone(pick));
        move |at: Point<Pixels>, last: bool, window: &mut Window, cx: &mut App| {
            let (x, y) = place(at, bounds);
            let tell = state.update(cx, |state, cx| {
                state.at = match part {
                    Part::Shades => Hsv(state.at.0, x, 1. - y),
                    // The end is the start's red again: just short of it, so the knob stays.
                    Part::Hues => Hsv((x * 6.).min(5.99), state.at.1, state.at.2),
                };
                cx.notify();
                let color = state.at.color();
                let soon = state.told.is_some_and(|told| told.elapsed() < EVERY);
                if color == state.known || (soon && !last) {
                    return None;
                }
                state.known = color;
                state.told = Some(Instant::now());
                Some(color)
            });
            if let Some(color) = tell {
                pick(color, window, cx);
            }
        }
    };
    let (held, go) = (state.clone(), to.clone());
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble
            || e.button != MouseButton::Left
            || !bounds.dilate(px(2.)).contains(&e.position)
        {
            return;
        }
        cx.stop_propagation();
        held.update(cx, |state, _| state.held = Some(part));
        go(e.position, false, window, cx);
    });
    let (held, go) = (state.clone(), to.clone());
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || held.read(cx).held != Some(part) {
            return;
        }
        cx.stop_propagation();
        if e.pressed_button == Some(MouseButton::Left) {
            go(e.position, false, window, cx);
        } else {
            held.update(cx, |state, _| state.held = None);
        }
    });
    let held = state.clone();
    window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && held.read(cx).held == Some(part) {
            cx.stop_propagation();
            held.update(cx, |state, _| state.held = None);
            to(e.position, true, window, cx);
        }
    });
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color;
        let state = window.use_keyed_state(self.id.clone(), cx, move |_, _| Picking {
            at: Hsv::of(color, Hsv(0., 1., 1.)),
            known: color,
            held: None,
            told: None,
        });
        // Chosen elsewhere meanwhile: a swatch, or the code beside it.
        let now = state.read(cx);
        if now.held.is_none() && now.known != color {
            state.update(cx, |state, _| {
                state.at = Hsv::of(color, state.at);
                state.known = color;
            });
        }
        let at = state.read(cx).at;
        let part = |part: Part| {
            let (state, pick) = (state.clone(), Rc::clone(&self.pick));
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    match part {
                        Part::Shades => paint_shades(bounds, at, window),
                        Part::Hues => paint_hues(bounds, at, window),
                    }
                    follow(part, bounds, &state, &pick, window);
                },
            )
            .cursor_pointer()
        };
        let id = self.id.clone();
        div()
            .id(self.id)
            .debug_selector(move || id.to_string())
            .w(self.width)
            .flex_none()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(part(Part::Shades).w_full().h(self.width * 0.6))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(swatch_dot(theme::scaled_px(24.), theme::fixed(at.color())))
                    .child(part(Part::Hues).flex_1().h(theme::scaled_px(10.))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_comes_back_as_it_went() {
        for color in [
            0x00ff_0000,
            0x0000_ff00,
            0x0000_00ff,
            0x00d9_6c3f,
            0x0012_3456,
            0x00ab_cdef,
            0x00ff_ffff,
            0x0080_8080,
            0,
        ] {
            let there = Hsv::of(color, Hsv(2., 1., 1.));
            assert_eq!(there.color(), color, "{color:06x} as {there:?}");
        }
    }

    /// Dragged to black or gray, the hue is still there on the way back.
    #[test]
    fn black_and_gray_keep_the_hue() {
        let was = Hsv(3.5, 0.8, 0.9);
        assert_eq!(Hsv::of(0, was), Hsv(3.5, 0.8, 0.));
        assert!((Hsv::of(0x0040_4040, was).0 - 3.5).abs() < f32::EPSILON);
    }
}
