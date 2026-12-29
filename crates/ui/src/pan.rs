// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Scrolling with the wheel button held, as browsers do: the further the pointer goes from where
//! it was pressed, the faster what is under it scrolls. Letting go ends it; a click with that
//! button leaves it on until the next press, key or turn of the wheel.
//!
//! [`area`] goes over what scrolls. What a click with that button does there already (a folder in
//! a new tab) waits for the button to come up without having moved: [`on_click`].

use std::time::Instant;

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, Global, HitboxBehavior, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point,
    ScrollEvent, ScrollHandle, Styled as _, Window, WindowId, canvas, point, px, size,
};

use crate::theme;

/// So near to where it was pressed nothing moves.
fn slack() -> Pixels {
    theme::scaled_px(12.)
}

type Click = Box<dyn FnOnce(&mut Window, &mut App)>;

/// The one going on: there is one pointer.
#[derive(Default)]
struct Panning(Option<Pan>);

impl Global for Panning {}

struct Pan {
    window: WindowId,
    /// Where what scrolls is.
    place: Bounds<Pixels>,
    from: Point<Pixels>,
    at: Point<Pixels>,
    /// The button is still down.
    held: bool,
    /// The pointer left the middle since.
    moved: bool,
    /// What a click there does.
    click: Option<Click>,
    stepped: Option<Instant>,
}

/// Pixels a second for a pointer `off` from the middle.
fn speed(off: Pixels) -> f32 {
    let far = f32::from(off.abs() - slack()).max(0.) / f32::from(theme::scaled_px(1.));
    far.powf(1.6) * f32::from(off).signum()
}

/// Whether the wheel button was pressed just now over something that scrolls: a click with it
/// goes to [`on_click`] then.
pub fn pressed(window: &Window, cx: &App) -> bool {
    let pan = cx.try_global::<Panning>().and_then(|p| p.0.as_ref());
    pan.is_some_and(|pan| {
        pan.held && !pan.moved && pan.window == window.window_handle().window_id()
    })
}

/// What the click does if the button comes up where it was pressed.
pub fn on_click(click: impl FnOnce(&mut Window, &mut App) + 'static, cx: &mut App) {
    if let Some(pan) = &mut cx.default_global::<Panning>().0 {
        pan.click = Some(Box::new(click));
    }
}

fn can_scroll(handle: &ScrollHandle) -> bool {
    let max = handle.max_offset();
    max.x >= px(0.5) || max.y >= px(0.5)
}

/// Goes over what `handle` scrolls, in the same `relative()` container.
pub fn area(handle: ScrollHandle) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |place, hitbox, window, cx| {
            let id = window.window_handle().window_id();
            step(&handle, place, id, window, cx);
            let scrolls = handle.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let on = cx.default_global::<Panning>().0.take();
                if on.is_some() {
                    // The press that ends it does nothing else.
                    cx.stop_propagation();
                    window.prevent_default();
                    window.refresh();
                    return;
                }
                if e.button != MouseButton::Middle
                    || !hitbox.is_hovered(window)
                    || !can_scroll(&scrolls)
                {
                    return;
                }
                cx.default_global::<Panning>().0 = Some(Pan {
                    window: id,
                    place,
                    from: e.position,
                    at: e.position,
                    held: true,
                    moved: false,
                    click: None,
                    stepped: None,
                });
                window.refresh();
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Scrolls on, and listens for what ends it, while it is this area's.
fn step(
    handle: &ScrollHandle,
    place: Bounds<Pixels>,
    id: WindowId,
    window: &mut Window,
    cx: &mut App,
) {
    let active = window.is_window_active();
    let slot = &mut cx.default_global::<Panning>().0;
    let Some(pan) = slot
        .as_mut()
        .filter(|pan| pan.window == id && pan.place == place)
    else {
        // The window was laid out anew: there is nobody left to go on with it.
        return;
    };
    if !active && !cfg!(any(test, feature = "test-support")) {
        *slot = None;
        return;
    }
    let off = pan.at - pan.from;
    let now = Instant::now();
    let since = pan
        .stepped
        .replace(now)
        .map_or(0., |last| now.duration_since(last).as_secs_f32().min(0.05));
    let max = handle.max_offset();
    let offset = handle.offset();
    handle.set_offset(point(
        (offset.x - px(speed(off.x) * since)).clamp(-max.x, px(0.)),
        (offset.y - px(speed(off.y) * since)).clamp(-max.y, px(0.)),
    ));
    let (from, sideways, down) = (pan.from, max.x >= px(0.5), max.y >= px(0.5));
    window.set_window_cursor_style(match (sideways, down) {
        (true, false) => CursorStyle::ResizeLeftRight,
        (false, _) => CursorStyle::ResizeUpDown,
        (true, true) => CursorStyle::Crosshair,
    });
    mark(from, sideways, down, window);
    window.request_animation_frame();

    window.on_mouse_event(|e: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture
            && let Some(pan) = &mut cx.default_global::<Panning>().0
        {
            pan.at = e.position;
            let off = e.position - pan.from;
            pan.moved |= off.x.abs() > slack() || off.y.abs() > slack();
            cx.stop_propagation();
        }
    });
    window.on_mouse_event(|e: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || e.button != MouseButton::Middle {
            return;
        }
        let slot = &mut cx.default_global::<Panning>().0;
        let Some(pan) = slot.as_mut().filter(|pan| pan.held) else {
            return;
        };
        pan.held = false;
        // One that ends a press let go in another window (`press_guard.rs`) counts no click.
        let clicked = !pan.moved && e.click_count > 0;
        let click = pan.click.take();
        if clicked && click.is_none() {
            return;
        }
        *slot = None;
        if clicked && let Some(click) = click {
            click(window, cx);
        }
        window.refresh();
    });
    window.on_mouse_event(|_: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            cx.default_global::<Panning>().0 = None;
            window.refresh();
        }
    });
    window.on_key_event(|_: &KeyDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && cx.default_global::<Panning>().0.take().is_some() {
            cx.stop_propagation();
            window.refresh();
        }
    });
}

/// The sign where it was pressed: a disc with an arrow for each way it scrolls.
fn mark(at: Point<Pixels>, sideways: bool, down: bool, window: &mut Window) {
    let radius = theme::scaled_px(14.);
    let disc = Bounds::centered_at(at, size(radius * 2., radius * 2.));
    window.paint_quad(
        gpui::fill(disc, theme::overlay())
            .corner_radii(radius)
            .border_widths(px(1.))
            .border_color(theme::line_strong()),
    );
    let dot = Bounds::centered_at(at, size(theme::s_4(), theme::s_4()));
    window.paint_quad(gpui::fill(dot, theme::text()).corner_radii(theme::s_2()));
    let (tip, base, half) = (radius * 0.72, radius * 0.44, radius * 0.26);
    let mut arrows = Vec::new();
    for way in [-1., 1.] {
        if down {
            arrows.push([
                point(at.x, at.y + tip * way),
                point(at.x - half, at.y + base * way),
                point(at.x + half, at.y + base * way),
            ]);
        }
        if sideways {
            arrows.push([
                point(at.x + tip * way, at.y),
                point(at.x + base * way, at.y - half),
                point(at.x + base * way, at.y + half),
            ]);
        }
    }
    for [tip, a, b] in arrows {
        let mut path = PathBuilder::fill();
        path.move_to(tip);
        path.line_to(a);
        path.line_to(b);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, theme::text());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_faster_further_out_and_still_in_the_middle() {
        assert!(speed(slack()).abs() < f32::EPSILON);
        assert!(speed(slack() * -0.5).abs() < f32::EPSILON);
        let (near, far) = (speed(slack() * 3.), speed(slack() * 20.));
        assert!(near > 50. && near < 400., "{near}");
        assert!(far > near * 10., "{far}");
        assert!(
            (speed(slack() * -3.) + near).abs() < 0.01,
            "both ways alike"
        );
    }
}
