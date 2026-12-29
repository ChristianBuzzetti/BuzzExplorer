// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The logo and Boberto alive, each a view of its own, so what moves in it draws nothing else
//! again.
//!
//! The logo moves as `BuzzAgent`'s does (`marca.js`): it looks at the pointer, blinks, and now and
//! then winks, nods or peeks. Boberto's own engine moves him (`crate::boberto`); here he is put on
//! his scene, inside its border. Both stand still with the system's animations off, or in a
//! window behind.

use std::cell::Cell;
use std::f32::consts::PI;
use std::hash::{BuildHasher as _, Hasher as _, RandomState};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arke_boberto::{BOX, CANVAS_AT, FEET, State};
use arke_ui::components::logo;
use gpui::{
    App, ClickEvent, Context, Div, Entity, IntoElement, MouseMoveEvent, Pixels, Point, Render,
    RenderImage, Size, Subscription, Task, Window, canvas, div, img, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};

use crate::boberto::{Art, Boberto, RADIUS, SHARPEST};
use crate::redraw::Stores;
use crate::settings::{LogoMotion, Settings, SettingsStore};
use crate::theme;

/// How high the logo in the sidebar is at 100%.
pub(super) const LOGO: f32 = 26.;
/// One of Boberto's units in the sidebar at 100%, and how many his scene is high.
const UNIT: f32 = 4.6;
const SCENE: f32 = 23.4;
/// How near the pointer has to be to be looked at, unless it is looked at everywhere.
const NEAR: f32 = 260.;
/// The same for a large logo (the Studio's), from its edge: it has room around it, and would
/// otherwise follow the pointer over the settings beside it.
const NEAR_LARGE: f32 = 130.;
/// The pointer this far away is looked at as far as the eyes go; nearer where the window ends
/// before that, down to `CLOSE`.
const FAR: f32 = 220.;
const CLOSE: f32 = 24.;
/// How often the pointer is looked for while it is outside the window, and once it has been still
/// there for a while.
const AWAY: Duration = Duration::from_millis(40);
const AWAY_STILL: Duration = Duration::from_millis(300);
/// The seconds between two frames of a movement of the logo.
const FRAME: f32 = 0.03;
const BLINK: f32 = 0.15;
const GESTURE: f32 = 1.65;

/// A number from 0 to 1, for when and where it looks next.
fn chance() -> f32 {
    let bits = RandomState::new().build_hasher().finish();
    f32::from(u16::try_from(bits & 0xffff).unwrap_or(0)) / 65535.
}

fn between(from: f32, to: f32) -> f32 {
    from + (to - from) * chance()
}

fn settings(cx: &App) -> Settings {
    SettingsStore::try_global(cx).map_or_else(Settings::default, |s| s.read(cx).settings.clone())
}

/// How the eyes shut and open along a blink.
fn opening(t: f32) -> f32 {
    if (0. ..1.).contains(&t) {
        (1. - 2. * t).abs()
    } else {
        1.
    }
}

#[derive(Clone, Copy)]
enum Blink {
    Once,
    /// One eye after the other.
    Wink,
    Twice,
}

/// Where the pointer is for the logo.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pointer {
    /// From the middle of the logo.
    away: (f32, f32),
    /// How far each way the eyes are all the way there: the edge of the window, if it is near.
    reach: (f32, f32),
    /// Outside the window.
    outside: bool,
}

impl Pointer {
    /// At `at`, for a logo whose middle is `from` in a window of `view`.
    fn new(at: Point<Pixels>, from: Point<Pixels>, view: Size<Pixels>) -> Self {
        let away = at - from;
        let room = |away: Pixels, before: Pixels, after: Pixels| {
            f32::from(if away < px(0.) { before } else { after }).clamp(CLOSE, FAR)
        };
        // In steps, so that a pointer that barely moved draws nothing; finer near by, where the
        // eyes turn more for each.
        let step = |v: Pixels, reach: f32| {
            let one = (reach / 36.).max(1.);
            (f32::from(v) / one).round() * one
        };
        let reach = (
            room(away.x, from.x, view.width - from.x),
            room(away.y, from.y, view.height - from.y),
        );
        Self {
            away: (step(away.x, reach.0), step(away.y, reach.1)),
            reach,
            outside: at.x < px(0.) || at.y < px(0.) || at.x > view.width || at.y > view.height,
        }
    }

    fn looked_at(self, motion: LogoMotion, side: f32) -> bool {
        match motion {
            LogoMotion::Pointer => true,
            LogoMotion::Mixed => {
                let away = self.away.0.hypot(self.away.1) - side / 2.;
                if side > LOGO {
                    away <= NEAR_LARGE
                } else {
                    // The pointer out of the window is followed by the small one, wherever it is.
                    self.outside || away <= NEAR
                }
            }
            LogoMotion::Own | LogoMotion::Still => false,
        }
    }

    /// Where the eyes go for it: each way by itself, so they reach the corners.
    fn gaze(self) -> (f32, f32) {
        let part = |away: f32, reach: f32| (away / reach).clamp(-1., 1.);
        let (x, y) = (
            part(self.away.0, self.reach.0),
            part(self.away.1, self.reach.1),
        );
        let long = x.hypot(y).max(1.);
        (x / long, y / long)
    }
}

/// What the logo does by itself, in seconds since it was made.
struct Life {
    since: Instant,
    /// When it was last drawn.
    last: f32,
    /// Where it looks now.
    eye: (f32, f32),
    /// Where it looks by itself, and until when.
    own: (f32, f32),
    next_look: f32,
    followed: bool,
    blink: Option<(f32, Blink)>,
    next_blink: f32,
    /// The wink, the nod and the peek take turns.
    gesture: Option<f32>,
    turn: u8,
    next_gesture: f32,
}

impl Life {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            last: 0.,
            eye: (0., 0.),
            own: (0., 0.),
            next_look: between(1., 3.),
            followed: false,
            blink: None,
            next_blink: 2.,
            gesture: None,
            turn: 0,
            next_gesture: between(4., 10.),
        }
    }

    /// Its face now, with the pointer at `pointer`, and when it changes next (seconds from
    /// now).
    #[expect(clippy::too_many_lines, reason = "each thing the logo does, in order")]
    fn step(
        &mut self,
        motion: LogoMotion,
        pointer: Option<Pointer>,
        side: f32,
    ) -> (logo::Face, f32) {
        let now = self.since.elapsed().as_secs_f32();
        let seen = pointer.filter(|p| p.looked_at(motion, side));
        let follows = motion == LogoMotion::Pointer || seen.is_some();
        let alone = !follows && motion != LogoMotion::Pointer;
        if alone && self.followed {
            self.own = (0., 0.);
            self.next_look = now + between(1.6, 3.2);
        }
        self.followed = follows;
        let mut goal = (0., 0.);
        if let Some(pointer) = seen {
            goal = pointer.gaze();
        } else if alone {
            if now >= self.next_look {
                self.own = if chance() < 0.35 {
                    (0., 0.)
                } else {
                    (between(-0.94, 0.94), between(-0.85, 0.85))
                };
                self.next_look = now + between(1.2, 4.);
            }
            goal = self.own;
        }
        // As much of the way at any frame rate as these are at 60 a second.
        let frames = ((now - self.last) * 60.).clamp(0., 6.);
        self.last = now;
        let ease = 1. - (1. - if alone { 0.09_f32 } else { 0.2 }).powf(frames);
        let (dx, dy) = ((goal.0 - self.eye.0) * ease, (goal.1 - self.eye.1) * ease);
        let mut busy = dx.hypot(dy) > 0.006;
        self.eye = if busy {
            (self.eye.0 + dx, self.eye.1 + dy)
        } else {
            goal
        };
        if self.blink.is_none() && now >= self.next_blink {
            let kind = if chance() < 0.15 {
                Blink::Twice
            } else {
                Blink::Once
            };
            self.blink = Some((now, kind));
        }
        let mut open = [1.; 2];
        if let Some((from, kind)) = self.blink {
            busy = true;
            let t = (now - from) / BLINK;
            let (eyes, long) = match kind {
                Blink::Once => ([opening(t); 2], 1.),
                Blink::Wink => ([opening(t), opening(t - 0.6)], 1.6),
                Blink::Twice => ([opening(t).min(opening(t - 1.3)); 2], 2.3),
            };
            open = eyes;
            if t >= long {
                self.blink = None;
                open = [1.; 2];
                self.next_blink = now + between(2.5, 6.);
            }
        }
        let (mut tilt, mut drop, mut grow) = (0., 0., 1.);
        if self.gesture.is_none() {
            if !alone {
                self.next_gesture = self.next_gesture.max(now + 3.);
            } else if now >= self.next_gesture {
                self.gesture = Some(now);
            }
        }
        if let Some(from) = self.gesture {
            busy = true;
            let t = ((now - from) / GESTURE).min(1.);
            let pulse = (PI * t).sin().powi(2);
            match self.turn {
                0 => {
                    tilt = -9. * pulse;
                    open[1] *= ((t - 0.48).abs() * 8.).min(1.);
                }
                1 => {
                    drop = 3.6 * pulse * (4. * PI * t).cos();
                    grow = 1. - 0.045 * pulse;
                }
                _ => {
                    tilt = 10. * pulse * (2. * PI * t).sin();
                    drop = -2.2 * pulse;
                    grow = 1. + 0.045 * pulse;
                }
            }
            if t >= 1. {
                self.turn = (self.turn + 1) % 3;
                self.gesture = None;
                self.next_gesture = now + between(8., 15.);
            }
        }
        let up = -self.eye.1.clamp(-1., 1.);
        let face = logo::Face {
            look: self.eye,
            open: open.map(|o| o * (1. + 0.16 * up)),
            tilt: tilt + self.eye.0 * 5.4,
            grow,
            drop: drop - 0.8 * up,
            stretch: (1. - 0.02 * up, 1. + 0.02 * up),
        };
        let mut next = self.next_blink;
        if alone {
            next = next.min(self.next_look).min(self.next_gesture);
        }
        (face, if busy { FRAME } else { (next - now).max(FRAME) })
    }
}

/// The user's logo, alive.
pub(super) struct Logo {
    /// How high it is at 100%.
    side: f32,
    life: Life,
    pointer: Option<Pointer>,
    /// The middle of it in the window.
    middle: Rc<Cell<Point<Pixels>>>,
    /// Behind something that covers the window.
    rests: bool,
    _stores: Vec<Subscription>,
    _active: Option<Subscription>,
    _next: Task<()>,
    _outside: Task<()>,
}

impl Logo {
    pub(super) fn new(side: f32, cx: &mut Context<Self>) -> Self {
        Self {
            side,
            life: Life::new(),
            pointer: None,
            middle: Rc::default(),
            rests: false,
            _outside: Task::ready(()),
            _stores: crate::redraw::follow(Stores::SETTINGS, cx),
            _active: None,
            _next: Task::ready(()),
        }
    }

    pub(super) fn rest(&mut self, rests: bool, cx: &mut Context<Self>) {
        if self.rests != rests {
            self.rests = rests;
            cx.notify();
        }
    }

    /// The pointer is at `at` in the window; whether that is news.
    fn pointer_at(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        let now = Pointer::new(at, self.middle.get(), window.viewport_size());
        if self.pointer == Some(now) {
            return false;
        }
        self.pointer = Some(now);
        let looks = now.looked_at(settings(cx).logo_motion, self.side) || self.life.followed;
        if looks && !self.rests {
            cx.notify();
        }
        true
    }

    /// Outside the window no event says where the pointer is: it is asked for, while there is
    /// something to see.
    fn follow_outside(window: &Window, cx: &Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut still = 0_u32;
            loop {
                let wait = if still > 50 { AWAY_STILL } else { AWAY };
                cx.background_executor().timer(wait).await;
                let moved = this.update_in(cx, |this, window, cx| {
                    let motion = settings(cx).logo_motion;
                    if this.rests
                        || !window.is_visible()
                        || !crate::motion::enabled()
                        || matches!(motion, LogoMotion::Own | LogoMotion::Still)
                    {
                        return false;
                    }
                    #[expect(clippy::cast_precision_loss, reason = "a point of a screen")]
                    let at = crate::platform::sys::cursor_at().map(|(x, y)| {
                        let scale = window.scale_factor();
                        point(px(x as f32 / scale), px(y as f32 / scale)) - window.bounds().origin
                    });
                    at.is_some_and(|at| this.pointer_at(at, window, cx))
                });
                match moved {
                    Ok(true) => still = 0,
                    Ok(false) => still = still.saturating_add(1),
                    Err(_) => return,
                }
            }
        })
    }

    fn blink(&mut self, cx: &mut Context<Self>) {
        let kind = match chance() {
            c if c < 0.33 => Blink::Once,
            c if c < 0.66 => Blink::Wink,
            _ => Blink::Twice,
        };
        self.life.blink = Some((self.life.since.elapsed().as_secs_f32(), kind));
        cx.notify();
    }
}

impl Render for Logo {
    #[expect(
        clippy::used_underscore_binding,
        reason = "kept only so that it ends with this"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        if self._active.is_none() {
            self._active = Some(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
            if !cfg!(test) {
                self._outside = Self::follow_outside(window, cx);
            }
        }
        let s = settings(cx);
        let lives = crate::motion::enabled() && s.logo_motion != LogoMotion::Still;
        let face = if lives {
            let (face, next) = self.life.step(s.logo_motion, self.pointer, self.side);
            // Its timer never ends in a test; those drive the pointer.
            // Behind another window it only follows the pointer.
            let lively = window.is_window_active() || self.life.followed;
            if lively && window.is_visible() && !self.rests && !cfg!(test) {
                self._next = cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(next))
                        .await;
                    while let Some(wait) = crate::calm::wait() {
                        cx.background_executor().timer(wait).await;
                    }
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
            }
            face
        } else {
            logo::Face::default()
        };
        let this = cx.entity().downgrade();
        let middle = Rc::clone(&self.middle);
        let follow = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                middle.set(bounds.center());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture {
                        let _ = this.update(cx, |this, cx| {
                            this.pointer_at(e.position, window, cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let side = theme::scaled_px(self.side);
        div()
            .id("companion")
            .relative()
            .flex_none()
            .size(side)
            .child(logo::logo(side, crate::brand::logo_look(&s), face))
            .child(follow)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| this.blink(cx)),
            )
    }
}

/// How long something loads before the logo says so: most of it is there sooner.
const PATIENCE: f32 = 0.25;

/// The user's logo while something loads: it looks from side to side and hops.
struct Busy {
    side: f32,
    since: Instant,
    _next: Task<()>,
}

impl Render for Busy {
    #[expect(
        clippy::used_underscore_binding,
        reason = "kept only so that it ends with this"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        let t = self.since.elapsed().as_secs_f32() - PATIENCE;
        let moves = crate::motion::enabled() && !cfg!(test);
        if t < 0. || moves {
            let wait = if t < 0. { -t } else { FRAME };
            if window.is_visible() && !cfg!(test) {
                self._next = cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(wait))
                        .await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
            }
        }
        let t = t.max(0.);
        let face = if moves {
            // A look each way in 2.4 seconds, with a hop at each end and a blink in the middle.
            let turn = (t * 2. * PI / 2.4).sin();
            let hop = (t * 2. * PI / 1.2).cos().mul_add(-0.5, 0.5).powi(3);
            logo::Face {
                look: (turn, -0.35 * hop),
                open: [opening((t % 2.4 - 1.15) / BLINK); 2],
                tilt: turn * 6.,
                drop: -7. * hop,
                stretch: (1. - 0.05 * hop, 1. + 0.05 * hop),
                ..logo::Face::default()
            }
        } else {
            logo::Face::default()
        };
        let side = theme::scaled_px(self.side);
        div()
            .size(side)
            .flex_none()
            .opacity((t / 0.2).min(1.))
            .child(logo::logo(
                side,
                crate::brand::logo_look(&settings(cx)),
                face,
            ))
    }
}

/// The logo at work, `side` high at 100%, for as long as it is drawn.
pub(crate) fn busy(side: f32, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    window.use_keyed_state("logo-busy", cx, move |_, _| Busy {
        side,
        since: Instant::now(),
        _next: Task::ready(()),
    })
}

/// Where Boberto is drawn, and how large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spot {
    pub(super) size: Size<Pixels>,
    /// One unit of his drawing.
    pub(super) unit: Pixels,
    /// The left and top of his box (`arke_boberto::BOX`) in it.
    pub(super) at: Point<Pixels>,
}

impl Spot {
    /// Standing on the lower edge of a scene of `size`.
    fn on_floor(size: Size<Pixels>, unit: Pixels) -> Self {
        Self {
            size,
            unit,
            at: point((size.width - unit * BOX.0) / 2., size.height - unit * FEET),
        }
    }

    /// In the middle of a scene of `size`, as large as fits it.
    pub(super) fn centered(size: Size<Pixels>) -> Self {
        let unit = (size.width / BOX.0).min(size.height / (BOX.1 - 3.));
        Self {
            size,
            unit,
            at: point(
                (size.width - unit * BOX.0) / 2.,
                (size.height - unit * BOX.1) / 2.,
            ),
        }
    }
}

/// How many pixels of the screen a pixel of his has, with `unit` for each of his.
pub(super) fn sharpness(unit: Pixels, window: &Window) -> f32 {
    window
        .scale_factor()
        .min(SHARPEST / f32::from(unit).max(1.))
}

/// A picture over the whole scene.
fn over(image: Arc<RenderImage>) -> gpui::Img {
    img(image).absolute().top_0().left_0().size_full()
}

/// The light that runs along a border: the ones that have one move as he does, with his frames.
fn border_light(id: &str, width: Pixels, since: Instant) -> Option<Div> {
    let t = if crate::motion::enabled() {
        since.elapsed().as_secs_f32()
    } else {
        2.
    };
    // There and back, `long` seconds each way.
    let way = |long: f32| 1. - ((t / long).rem_euclid(2.) - 1.).abs();
    let light = |a: f32| gpui::Rgba {
        a,
        ..theme::blend(theme::signal(), theme::fixed(0xd8_f6ff), 0.44)
    };
    let half = |from: gpui::Rgba, to: gpui::Rgba| {
        div().flex_1().h_full().bg(linear_gradient(
            90.,
            linear_color_stop(from, 0.),
            linear_color_stop(to, 1.),
        ))
    };
    match id {
        "barrido" => {
            let k = way(4.);
            let k = k * k * (3. - 2. * k);
            let bar = width * 0.4;
            Some(
                div()
                    .absolute()
                    .top_0()
                    .left(width * 0.3 + bar * (0.74 * (2. * k - 1.)))
                    .w(bar)
                    .h(px(3.))
                    .flex()
                    .child(half(light(0.), light(1.)))
                    .child(half(light(1.), theme::fixed(0xff_ffff)))
                    .child(half(theme::fixed(0xff_ffff), light(1.)))
                    .child(half(light(1.), light(0.))),
            )
        }
        "gemelos" => {
            let dot = |color: u32, k: f32| {
                div()
                    .absolute()
                    .left(width * (0.18 + 0.64 * k) - px(3.))
                    .size(px(6.))
                    .rounded(theme::R_FULL)
                    .bg(theme::fixed(0xff_ffff))
                    .shadow(vec![gpui::BoxShadow {
                        color: theme::fixed(color).into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(9.),
                        spread_radius: px(2.),
                        inset: false,
                    }])
            };
            let k = way(9.);
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .child(dot(0xff_bc78, k).top(px(-3.)))
                    .child(dot(0x6e_daff, 1. - k).bottom(px(-3.))),
            )
        }
        _ => None,
    }
}

/// Boberto on his scene, inside its border: `border` instead of the one chosen while one is
/// tried. He himself only while `here`.
pub(super) fn scene(
    boberto: &Entity<Boberto>,
    spot: Spot,
    border: Option<&str>,
    here: bool,
    since: Instant,
    window: &Window,
    cx: &mut App,
) -> Div {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a part of a window: some hundreds of pixels"
    )]
    let whole = |v: Pixels| f32::from(v).round().clamp(1., 4000.) as u16;
    let (w, h) = (whole(spot.size.width), whole(spot.size.height));
    let sharp = window.scale_factor().min(1.5);
    let (state, him, back, frame) = boberto.update(cx, |b, cx| {
        let state: Rc<State> = Rc::clone(&b.state);
        let him = b.picture.clone().filter(|_| here);
        let mut made = |art: Art| b.art(art, sharp, cx);
        let back = (!state.back.is_empty())
            .then(|| made(Art::Back(state.back.clone(), w, h)))
            .flatten();
        let id = border.unwrap_or(&state.border);
        let frame = (!id.is_empty())
            .then(|| made(Art::Border(id.to_owned(), w, h)))
            .flatten();
        (state, him, back, frame)
    });
    let id = border.unwrap_or(&state.border);
    // "Pulse" beats, four seconds each time.
    let beat = if id == "pulso" && crate::motion::enabled() {
        0.74 + 0.26 * (since.elapsed().as_secs_f32() * PI / 2.).cos()
    } else {
        1.
    };
    div()
        .relative()
        .w(spot.size.width)
        .h(spot.size.height)
        .flex_none()
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(RADIUS))
                .overflow_hidden()
                .children(back.map(|image| {
                    over(image)
                        .rounded(px(RADIUS))
                        .opacity(state.back_opacity / 100.)
                })),
        )
        .children(him.map(|image| {
            img(image)
                .absolute()
                .left(spot.at.x)
                .top(spot.at.y)
                .w(spot.unit * BOX.0)
                .h(spot.unit * BOX.1)
        }))
        .children(frame.map(|image| over(image).opacity(beat)))
        .children(border_light(id, spot.size.width, since))
}

/// Tells Boberto where the pointer is over his scene, `spot`, drawn where this is; `inside`
/// remembers between frames whether it was.
pub(super) fn watch_pointer(
    boberto: &Entity<Boberto>,
    spot: Spot,
    inside: &Rc<Cell<bool>>,
    corner: &Rc<Cell<Point<Pixels>>>,
) -> impl IntoElement {
    let (boberto, inside, corner) = (boberto.clone(), Rc::clone(inside), Rc::clone(corner));
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            corner.set(bounds.origin);
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture {
                    return;
                }
                let over = bounds.contains(&e.position);
                if over {
                    let (x, y) = on_canvas(e.position - bounds.origin, spot);
                    boberto.read(cx).pointer(x, y);
                } else if inside.get() {
                    boberto.read(cx).leave();
                }
                inside.set(over);
            });
        },
    )
    .absolute()
    .inset_0()
}

/// A point of the scene on his own canvas.
pub(super) fn on_canvas(at: Point<Pixels>, spot: Spot) -> (f32, f32) {
    let left = spot.at.x + spot.unit * CANVAS_AT.0;
    let top = spot.at.y + spot.unit * CANVAS_AT.1;
    (f32::from(at.x - left), f32::from(at.y - top))
}

type OpenStudio = Rc<dyn Fn(&mut Window, &mut App)>;

/// Boberto at the foot of the sidebar: him on his scene, and under it what he is doing, or
/// "Customize" while the pointer is there.
pub(super) struct Dock {
    boberto: Entity<Boberto>,
    open: OpenStudio,
    width: Rc<Cell<Pixels>>,
    inside: Rc<Cell<bool>>,
    corner: Rc<Cell<Point<Pixels>>>,
    since: Instant,
    /// Behind something that covers the window.
    rests: bool,
    /// The last change of his drawn here ([`Boberto::changes`]).
    drawn: u64,
    _watch: Subscription,
    _active: Option<Subscription>,
}

impl Dock {
    pub(super) fn new(
        open: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let boberto = Boberto::shared(cx);
        Self {
            _watch: cx.observe(&boberto, |this, boberto, cx| {
                // While he is on the Studio's stage, or behind a dialog, his pictures are not
                // for here.
                let b = boberto.read(cx);
                let changes = b.changes;
                let away = this.rests || b.staged;
                if std::mem::replace(&mut this.drawn, changes) != changes || !away {
                    cx.notify();
                }
            }),
            boberto,
            open: Rc::new(open),
            width: Rc::default(),
            inside: Rc::default(),
            corner: Rc::default(),
            since: Instant::now(),
            rests: false,
            drawn: 0,
            _active: None,
        }
    }

    pub(super) fn rest(&mut self, rests: bool, cx: &mut Context<Self>) {
        if self.rests != rests {
            self.rests = rests;
            if rests {
                self.boberto.update(cx, |b, _| b.set_hidden(true));
            }
            cx.notify();
        }
    }

    /// How high he is with his scene, the floor and the line under it.
    pub(super) fn height() -> Pixels {
        theme::scaled_px(UNIT) * SCENE + px(1.) + theme::s_4() + theme::h_ctl_sm()
    }

    /// The line under him.
    fn label(&self, cx: &Context<Self>) -> impl IntoElement {
        let b = self.boberto.read(cx);
        let doing = if b.staged {
            t!("studio.in_studio").into_owned()
        } else {
            b.doing.clone()
        };
        let open = Rc::clone(&self.open);
        div()
            .id("boberto-label")
            .debug_selector(|| "boberto-label".to_owned())
            .group("boberto-label")
            .w_full()
            .px(theme::s_4())
            .h(theme::h_ctl_sm())
            .mt(theme::s_4())
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_8())
            .rounded(theme::r_4())
            .text_size(theme::fs_12())
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .font_weight(theme::FW_STRONG)
                    .child("Boberto"),
            )
            .child(
                div()
                    .relative()
                    .min_w_0()
                    .flex()
                    .justify_end()
                    .text_color(theme::text_muted())
                    .child(
                        div()
                            .truncate()
                            .group_hover("boberto-label", |s| s.text_color(theme::signal()))
                            .child(doing),
                    ),
            )
            .tooltip(crate::workspace::tooltip(
                t!("boberto.customize").into_owned(),
            ))
            .on_click(move |_: &ClickEvent, window, cx| open(window, cx))
    }
}

/// The light on the floor he stands on.
fn floor() -> Div {
    let light = |a: f32| gpui::Rgba {
        a,
        ..theme::signal()
    };
    let edge = |from: f32, to: f32| {
        div().flex_1().h(px(1.)).bg(linear_gradient(
            90.,
            linear_color_stop(light(from), 0.),
            linear_color_stop(light(to), 1.),
        ))
    };
    div()
        .w_full()
        .px(theme::s_12())
        .flex()
        .child(edge(0., 0.8))
        .child(edge(0.8, 0.))
}

impl Render for Dock {
    #[expect(
        clippy::used_underscore_binding,
        reason = "kept only so that it ends with this"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        if self._active.is_none() {
            let boberto = self.boberto.clone();
            self._active = Some(cx.observe_window_activation(window, move |_, _, cx| {
                // Once the window that comes in front has it, if one does.
                let boberto = boberto.clone();
                cx.defer(move |cx| boberto.update(cx, |b, cx| b.windows_changed(cx)));
            }));
        }
        let unit = theme::scaled_px(UNIT);
        let staged = self.boberto.read(cx).staged;
        if !staged && !self.rests {
            let sharp = sharpness(unit, window);
            self.boberto
                .update(cx, |b, cx| b.seen(f32::from(unit), sharp, cx));
        }
        let spot = Spot::on_floor(size(self.width.get().max(px(1.)), unit * SCENE), unit);
        let measure = {
            let width = Rc::clone(&self.width);
            let this = cx.entity().downgrade();
            canvas(
                move |bounds, _, cx| {
                    if width.replace(bounds.size.width) != bounds.size.width {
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
        let known = self.width.get() > px(1.);
        let scene =
            known.then(|| scene(&self.boberto, spot, None, !staged, self.since, window, cx));
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("boberto-scene")
                    .debug_selector(|| "boberto-scene".to_owned())
                    .relative()
                    .w_full()
                    .h(spot.size.height)
                    .child(measure)
                    .children(scene)
                    .child(watch_pointer(
                        &self.boberto,
                        spot,
                        &self.inside,
                        &self.corner,
                    ))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        // As in BuzzAgent: he answers a click if he is told to, and otherwise it
                        // opens the Studio.
                        let b = this.boberto.read(cx);
                        if b.staged || b.state.click == "Sin efecto" || !crate::motion::enabled() {
                            (this.open)(window, cx);
                        } else {
                            let (x, y) = on_canvas(e.position() - this.corner.get(), spot);
                            b.click(x, y);
                        }
                    })),
            )
            .child(floor())
            .child(self.label(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Pointer {
        Pointer::new(
            point(px(x), px(y)),
            point(px(26.), px(24.)),
            size(px(1200.), px(800.)),
        )
    }

    /// In the corner of the window the eyes go as far to its near edges as to the far ones.
    #[test]
    fn the_logo_looks_all_the_way_to_the_near_edges() {
        assert!(at(0., 24.).gaze().0 < -0.95, "the left edge");
        assert!(at(26., 0.).gaze().1 < -0.95, "the top");
        assert!(at(400., 24.).gaze().0 > 0.95, "the right");
        let (x, y) = at(0., 0.).gaze();
        assert!(x < -0.6 && y < -0.6, "the corner: {x} {y}");
        let (x, y) = at(26., 24.).gaze();
        assert!(x.abs() < 0.01 && y.abs() < 0.01, "over it: {x} {y}");
    }

    /// By default it follows a pointer near it or outside the window, and is on its own while
    /// the files are worked with.
    #[test]
    fn the_logo_follows_a_pointer_outside() {
        assert!(at(-500., 300.).looked_at(LogoMotion::Mixed, LOGO));
        assert!(at(100., 100.).looked_at(LogoMotion::Mixed, LOGO));
        assert!(!at(900., 600.).looked_at(LogoMotion::Mixed, LOGO));
        // A large one follows from a little beyond its edge, and nothing outside the window.
        assert!(at(300., 24.).looked_at(LogoMotion::Mixed, 330.));
        assert!(!at(400., 24.).looked_at(LogoMotion::Mixed, 330.));
        assert!(!at(-500., 300.).looked_at(LogoMotion::Mixed, 330.));
        assert!(!at(-500., 300.).looked_at(LogoMotion::Own, LOGO));
    }
}
