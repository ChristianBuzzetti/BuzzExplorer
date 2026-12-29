// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `BuzzAgent`'s orb in the app: it is drawn on a thread of its own
//! (`arke_platform::windows::orb`), one for all the windows, and the views show its last picture
//! ([`Orb`]). It breathes, looks around, follows the pointer and turns when it is dragged, as it
//! does there.
//!
//! The thread sleeps while nobody sees it: no window in front, or no view that draws its
//! pictures.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use arke_platform::orb::{Backdrop, Look, Moment};
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage};

use crate::platform::sys::OrbPainter;

/// From one of its pictures to the next.
const FRAME: Duration = Duration::from_millis(16);
/// Pictures nobody showed before it stops.
const UNSEEN: u32 = 40;
/// How it is while it doesn't move.
const RESTING: f32 = 0.58;

/// A picture that stays: a design, a background, or the one behind the orb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Still {
    Design(u8),
    Back(u8),
    Scene,
    /// Behind it in the voice panel.
    Voice,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drawing {
    Orb(u32, Look),
    Back(Backdrop),
}

/// What the pointer does, from the middle of the sphere in radiuses, up being positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hand {
    At(f32, f32),
    Gone,
    /// It took the sphere, moved it so many diameters from there (down being positive), and let
    /// go.
    Take,
    Turn(f32, f32),
    Drop,
}

enum Ask {
    Be(Look, u32, f32),
    Hand(Hand),
    Hidden(bool),
    Still(Still, Drawing),
}

enum News {
    Picture(Option<Arc<RenderImage>>),
    Still(Still, Option<Arc<RenderImage>>),
}

fn image(pixels: Vec<u8>, width: u32, height: u32) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// The facing `from` turned by a drag of (`dx`, `dy`) diameters, around the screen's axes.
fn turned(from: [f32; 9], dx: f32, dy: f32) -> [f32; 9] {
    let far = dx.hypot(dy);
    let angle = (far % 2.) * std::f32::consts::PI;
    if angle == 0. {
        return from;
    }
    let (a, b) = (-dy / far, -dx / far);
    let (s, c) = angle.sin_cos();
    let k = 1. - c;
    let mut to = [0.; 9];
    for i in 0..3 {
        let (x, y, z) = (from[i], from[i + 3], from[i + 6]);
        to[i] = x * (c + a * a * k) + y * a * b * k - z * b * s;
        to[i + 3] = x * a * b * k + y * (c + b * b * k) + z * a * s;
        to[i + 6] = x * b * s - y * a * s + z * c;
    }
    to
}

/// The orb's own movement (`voz-orbe.js`, "ambiente").
struct Life {
    speed: f32,
    phase: f32,
    clock: f32,
    voice: f32,
    gaze: (f32, f32),
    /// The pointer: on the sphere, or somewhere near it; where; how fast it goes.
    touches: bool,
    near: Option<(f32, f32)>,
    last: (f32, f32),
    hurry: f32,
    presence: f32,
    /// Where on the sphere it is felt, and where that goes.
    felt: (f32, f32),
    to: (f32, f32),
    force: f32,
    wave: f32,
    facing: [f32; 9],
    /// How it was turned when it was taken.
    taken: Option<[f32; 9]>,
}

impl Life {
    fn new() -> Self {
        Self {
            speed: 1.,
            phase: RESTING,
            clock: 0.,
            voice: 0.,
            gaze: (0., 0.),
            touches: false,
            near: None,
            last: (0., 0.),
            hurry: 0.,
            presence: 0.,
            felt: (0., 0.),
            to: (0., 0.),
            force: 0.,
            wave: 0.,
            facing: Moment::default().facing,
            taken: None,
        }
    }

    fn hand(&mut self, hand: Hand) {
        match hand {
            Hand::At(..) if self.taken.is_some() => {}
            Hand::At(h, v) => {
                let far = h.hypot(v);
                self.hurry = (self.hurry + (h - self.last.0).hypot(v - self.last.1)).min(3.);
                self.last = (h, v);
                // Outside the sphere the gaze goes on toward its edge, ever less.
                let scale = if far > 1. {
                    (1. + far.ln() * 0.35) / far
                } else {
                    1.
                };
                self.near = Some(((h * scale).clamp(-1., 1.), (v * scale).clamp(-1., 1.)));
                self.touches = far * far <= 1.15;
                if self.touches {
                    self.to = (h.clamp(-1., 1.), v.clamp(-1., 1.));
                    if self.force < 0.002 {
                        self.felt = self.to;
                    }
                }
            }
            Hand::Gone => (self.touches, self.near) = (false, None),
            Hand::Take => self.taken = Some(self.facing),
            Hand::Turn(dx, dy) => {
                if let Some(from) = self.taken {
                    self.facing = turned(from, dx, dy);
                    (self.touches, self.near) = (false, None);
                    (self.force, self.presence, self.hurry) = (0., 0., 0.);
                }
            }
            Hand::Drop => self.taken = None,
        }
    }

    fn step(&mut self, passed: f32) {
        let dt = passed.clamp(0., 0.04) * self.speed;
        let ease = |rate: f32| 1. - (-rate * dt).exp();
        self.clock += dt;
        let clock = self.clock;
        self.hurry *= (-5. * dt).exp();
        let there = if self.touches {
            1.
        } else if self.near.is_some() {
            0.45
        } else {
            0.
        };
        self.presence += (there - self.presence) * ease(5.);
        let breath = 0.5 + 0.5 * (clock * 1.15).sin();
        let voice = 0.12 + 0.16 * breath + self.presence * 0.2 + (self.hurry * 0.08).min(0.25);
        self.voice += (voice.min(1.) - self.voice) * ease(4.);
        // With no pointer the gaze wanders on a slow curve.
        let free = (
            0.42 * (clock * 0.23).sin() + 0.14 * (clock * 0.71 + 1.3).sin(),
            -(0.30 * (clock * 0.31 + 0.7).sin() + 0.10 * (clock * 0.53).cos()),
        );
        let weight = (self.presence * 1.6).min(1.);
        let near = self.near.map_or(free, |(h, v)| (h * 0.9, v * 0.9));
        self.gaze.0 += (free.0 + (near.0 - free.0) * weight - self.gaze.0) * ease(5.);
        self.gaze.1 += (free.1 + (near.1 - free.1) * weight - self.gaze.1) * ease(5.);
        let away = (self.to.0 - self.felt.0, self.to.1 - self.felt.1);
        let pull = (6. * away.0.hypot(away.1)).min(1.);
        let force = if self.touches { 0.82 + 0.18 * pull } else { 0. };
        self.force += (force - self.force) * ease(if self.touches { 15. } else { 6. });
        self.wave = (self.wave + dt * (2.4 + 5.5 * pull)) % std::f32::consts::TAU;
        self.felt.0 += away.0 * ease(26.);
        self.felt.1 += away.1 * ease(26.);
        self.phase = (self.phase + dt * (0.65 + self.voice * 0.48)) % (200. * std::f32::consts::PI);
    }

    fn moment(&self) -> Moment {
        if self.speed == 0. {
            return Moment {
                facing: self.facing,
                ..Moment::default()
            };
        }
        Moment {
            time: self.phase,
            voice: self.voice,
            gaze: [self.gaze.0, self.gaze.1],
            pointer: [self.felt.0, self.felt.1, self.force, self.wave],
            facing: self.facing,
        }
    }
}

/// The painter's thread: until nobody can ask it any more.
struct Host {
    painter: OrbPainter,
    life: Life,
    look: Option<(Look, u32)>,
    hidden: bool,
    news: flume::Sender<News>,
    /// The last picture was taken by the views: none is made for nobody.
    taken: Arc<AtomicBool>,
}

impl Host {
    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Be(look, side, speed) => {
                self.look = Some((look, side));
                self.life.speed = speed;
            }
            Ask::Hand(hand) => self.life.hand(hand),
            Ask::Hidden(hidden) => self.hidden = hidden,
            Ask::Still(what, drawing) => {
                let drawn = match drawing {
                    Drawing::Orb(side, look) => {
                        let now = Moment {
                            time: 3.,
                            voice: 0.25,
                            ..Moment::default()
                        };
                        self.painter
                            .orb(side, &look, &now)
                            .map(|pixels| image(pixels, side, side))
                    }
                    Drawing::Back(of) => self
                        .painter
                        .backdrop(&of)
                        .map(|pixels| image(pixels, of.width, of.height)),
                };
                let _ = self.news.send(News::Still(what, noted(drawn)));
            }
        }
    }

    fn picture(&mut self) {
        let Some((look, side)) = self.look else {
            return;
        };
        let drawn = self
            .painter
            .orb(side, &look, &self.life.moment())
            .map(|pixels| image(pixels, side, side));
        self.taken.store(false, Ordering::Release);
        let _ = self.news.send(News::Picture(noted(drawn)));
    }

    fn run(mut self, asks: &flume::Receiver<Ask>) {
        let mut last = Instant::now();
        // It moves, or something of it changed.
        let mut changed = true;
        loop {
            let moves = !self.hidden && self.look.is_some() && self.life.speed > 0.;
            let first = if moves || (changed && !self.hidden && self.look.is_some()) {
                let wait =
                    crate::calm::wait().unwrap_or_else(|| FRAME.saturating_sub(last.elapsed()));
                match asks.recv_timeout(wait) {
                    Ok(ask) => Some(ask),
                    Err(_) if asks.is_disconnected() => return,
                    Err(_) => None,
                }
            } else {
                match asks.recv() {
                    Ok(ask) => Some(ask),
                    Err(_) => return,
                }
            };
            let mut stills: Vec<(Still, Drawing)> = Vec::new();
            for ask in first.into_iter().chain(asks.try_iter()) {
                changed = true;
                // Of the same picture only the last one asked for counts.
                if let Ask::Still(what, drawing) = ask {
                    stills.retain(|(other, _)| *other != what);
                    stills.push((what, drawing));
                } else {
                    self.answer(ask);
                }
            }
            for (what, drawing) in stills {
                self.answer(Ask::Still(what, drawing));
            }
            if self.hidden || last.elapsed() < FRAME || crate::calm::wait().is_some() {
                continue;
            }
            let passed = last.elapsed().as_secs_f32();
            last = Instant::now();
            if self.life.taken.is_none() {
                self.life.step(passed);
            }
            if self.taken.load(Ordering::Acquire) {
                self.picture();
                changed = false;
            }
        }
    }
}

fn noted<E: std::fmt::Display>(
    drawn: Result<Option<Arc<RenderImage>>, E>,
) -> Option<Arc<RenderImage>> {
    drawn.unwrap_or_else(|e| {
        log::warn!("the orb: {e}");
        None
    })
}

struct Shared(Entity<Orb>);

impl Global for Shared {}

/// What the views show of it.
pub(crate) struct Orb {
    ask: flume::Sender<Ask>,
    /// It now, `arke_platform::orb::ROOM` times as wide as its sphere.
    pub(crate) picture: Option<Arc<RenderImage>>,
    stills: HashMap<Still, (Drawing, Option<Arc<RenderImage>>)>,
    /// Counts what changed other than its picture.
    pub(crate) changes: u64,
    be: Option<(Look, u32, f32)>,
    hidden: bool,
    unseen: u32,
    taken: Arc<AtomicBool>,
}

impl Orb {
    /// The one there is, started the first time a view wants it.
    pub(crate) fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let shared = cx.new(Self::start);
        cx.set_global(Shared(shared.clone()));
        shared
    }

    fn start(cx: &mut Context<Self>) -> Self {
        let (ask, asks) = flume::unbounded();
        let taken = Arc::new(AtomicBool::new(true));
        // Not in the tests, which have no graphics card to draw with.
        if !cfg!(test) {
            let (news, heard) = flume::unbounded();
            let shown = Arc::clone(&taken);
            arke_platform::spawn_thread("orb", move || match OrbPainter::new() {
                Ok(painter) => Host {
                    painter,
                    life: Life::new(),
                    look: None,
                    hidden: false,
                    news,
                    taken: shown,
                }
                .run(&asks),
                Err(e) => log::warn!("the orb can't be drawn: {e}"),
            });
            cx.spawn(async move |this, cx| {
                while let Ok(news) = heard.recv_async().await {
                    let more: Vec<News> = heard.try_iter().collect();
                    let told = this.update(cx, |this, cx| {
                        for news in std::iter::once(news).chain(more) {
                            this.hear(news, cx);
                        }
                        cx.notify();
                    });
                    if told.is_err() {
                        return;
                    }
                }
            })
            .detach();
        }
        Self {
            ask,
            picture: None,
            stills: HashMap::new(),
            changes: 0,
            be: None,
            hidden: false,
            unseen: 0,
            taken,
        }
    }

    fn tell(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        let old = match news {
            News::Picture(picture) => {
                self.taken.store(true, Ordering::Release);
                self.unseen += 1;
                if self.unseen > UNSEEN {
                    self.set_hidden(true);
                }
                std::mem::replace(&mut self.picture, picture)
            }
            News::Still(what, image) => {
                self.changes += 1;
                self.stills
                    .get_mut(&what)
                    .and_then(|still| std::mem::replace(&mut still.1, image))
            }
        };
        if let Some(old) = old {
            crate::media::drop_image_later(old, cx);
        }
    }

    fn set_hidden(&mut self, hidden: bool) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.tell(Ask::Hidden(hidden));
        }
    }

    /// A view shows it as `look`, in a picture of `side` pixels, going at `speed`.
    pub(crate) fn seen(&mut self, look: Look, side: u32, speed: f32, cx: &App) {
        self.unseen = 0;
        // Its first picture is made even behind another window.
        self.set_hidden(self.picture.is_some() && cx.active_window().is_none());
        let speed = if crate::motion::enabled() { speed } else { 0. };
        let be = (look, side, speed);
        if self.be != Some(be) {
            self.be = Some(be);
            self.tell(Ask::Be(look, side, speed));
        }
    }

    pub(crate) fn hand(&self, hand: Hand) {
        self.tell(Ask::Hand(hand));
    }

    /// The picture of `what`; the one it had before, or none, until `drawing` is made.
    pub(crate) fn still(&mut self, what: Still, drawing: Drawing) -> Option<Arc<RenderImage>> {
        let still = self.stills.entry(what);
        let asked = match &still {
            std::collections::hash_map::Entry::Occupied(there) => there.get().0 == drawing,
            std::collections::hash_map::Entry::Vacant(_) => false,
        };
        let still = still.or_insert((drawing, None));
        if !asked {
            still.0 = drawing;
            let _ = self.ask.send(Ask::Still(what, drawing));
        }
        still.1.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_with_the_hand_and_stays_a_turn() {
        let from = Moment::default().facing;
        // Half a diameter is a quarter of a turn, a whole one is half of it.
        let quarter = turned(from, 0.5, 0.);
        let half = turned(quarter, 0.5, 0.);
        let direct = turned(from, 1., 0.);
        for (a, b) in half.iter().zip(direct) {
            assert!((a - b).abs() < 1e-5);
        }
        let row = |i: usize| {
            quarter[i] * quarter[i]
                + quarter[i + 3] * quarter[i + 3]
                + quarter[i + 6] * quarter[i + 6]
        };
        for i in 0..3 {
            assert!((row(i) - 1.).abs() < 1e-5);
        }
    }

    #[test]
    fn it_feels_the_pointer_and_forgets_it() {
        let mut life = Life::new();
        let go = |life: &mut Life| {
            for _ in 0..200 {
                life.step(0.016);
            }
        };
        life.hand(Hand::At(0.4, 0.2));
        go(&mut life);
        assert!(life.force > 0.7, "it is felt on the sphere");
        assert!((life.felt.0 - 0.4).abs() < 0.01);
        assert!(life.gaze.0 > 0.3, "and looked at");
        life.hand(Hand::At(9., 0.));
        go(&mut life);
        assert!(life.force < 0.01, "not felt from afar");
        assert!(life.gaze.0 > 0.6, "but looked at");
        life.hand(Hand::Gone);
        go(&mut life);
        assert!(life.gaze.0 < 0.6);
        life.speed = 0.;
        assert_eq!(life.moment(), Moment::default(), "still");
    }
}
