// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The looks the wheel can have, which the user picks in the Studio. Each paints the same slices
//! in the same places; only what they are made of is its own.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use gpui::{
    Background, Bounds, PathBuilder, Pixels, Point, Rgba, Window, linear_color_stop,
    linear_gradient, point, px,
};

use super::{INNER, OUTER, angle};
use crate::settings::{LogoColor, Settings, WheelSkin};
use crate::theme;

/// A skin in a color.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub(crate) skin: WheelSkin,
    main: Rgba,
}

/// What is written on a skin.
pub(super) struct Inks {
    pub(super) text: Rgba,
    pub(super) icon: Rgba,
    /// On the slice under the pointer.
    pub(super) over: Rgba,
    /// The middle, its edge, and what is written on it.
    pub(super) middle: Background,
    pub(super) edge: Rgba,
    pub(super) title: Rgba,
    pub(super) dot: Rgba,
}

const NIGHT: u32 = 0x0b_0d14;
const PALE: u32 = 0xf4_f4f5;
const DARK: u32 = 0x1d_1f26;
const DIAL: u32 = 0xf3_f1ea;

use theme::{blend, faded, fixed};

impl Look {
    /// `skin` in `color`; the accent unless it is one of the user's.
    pub(crate) fn new(skin: WheelSkin, color: LogoColor) -> Self {
        let main = match color {
            LogoColor::Color(color) => fixed(color),
            LogoColor::Auto | LogoColor::Accent => theme::signal(),
        };
        Self { skin, main }
    }

    pub(crate) fn of(settings: &Settings) -> Self {
        Self::new(settings.wheel_skin, settings.wheel_color)
    }

    /// The disc under all of it, unless its slices stand by themselves.
    pub(super) fn disc(self) -> Option<Background> {
        let night = fixed(NIGHT);
        Some(match self.skin {
            WheelSkin::Bubbles | WheelSkin::Petals | WheelSkin::Halo => return None,
            WheelSkin::Classic | WheelSkin::Line | WheelSkin::Relief => theme::frame_solid().into(),
            WheelSkin::Glass => faded(theme::overlay(), 0.78).into(),
            WheelSkin::Prism => slope(150., theme::overlay(), theme::frame_solid()),
            WheelSkin::Orbit => slope(150., blend(night, self.main, 0.16), night),
            WheelSkin::Hologram | WheelSkin::Silk => blend(night, self.main, 0.06).into(),
            WheelSkin::Neon | WheelSkin::Aurora | WheelSkin::Vinyl => night.into(),
            WheelSkin::Radar => blend(night, self.main, 0.10).into(),
            WheelSkin::Gem => blend(night, self.main, 0.22).into(),
            WheelSkin::Rainbow => fixed(PALE).into(),
            WheelSkin::Dial => fixed(DIAL).into(),
        })
    }

    pub(super) fn inks(self) -> Inks {
        let (night, pale) = (fixed(NIGHT), fixed(PALE));
        let on_main = theme::ink_on(self.main);
        let lit = |middle: Background, over: Rgba| Inks {
            text: pale,
            icon: blend(self.main, pale, 0.45),
            over,
            middle,
            edge: faded(self.main, 0.55),
            title: pale,
            dot: self.main,
        };
        let plain = Inks {
            text: theme::text(),
            icon: theme::text_muted(),
            over: on_main,
            middle: theme::overlay().into(),
            edge: theme::line(),
            title: theme::text(),
            dot: self.main,
        };
        match self.skin {
            WheelSkin::Classic
            | WheelSkin::Bubbles
            | WheelSkin::Petals
            | WheelSkin::Glass
            | WheelSkin::Halo
            | WheelSkin::Prism
            | WheelSkin::Relief => plain,
            WheelSkin::Line => Inks {
                over: theme::text(),
                ..plain
            },
            WheelSkin::Neon | WheelSkin::Radar | WheelSkin::Orbit | WheelSkin::Hologram => {
                lit(night.into(), pale)
            }
            WheelSkin::Silk => Inks {
                icon: pale,
                ..lit(night.into(), fixed(DARK))
            },
            WheelSkin::Aurora => lit(night.into(), fixed(DARK)),
            WheelSkin::Gem => lit(blend(night, self.main, 0.35).into(), on_main),
            WheelSkin::Vinyl => Inks {
                edge: faded(night, 0.),
                title: on_main,
                dot: on_main,
                ..lit(self.main.into(), on_main)
            },
            WheelSkin::Rainbow => Inks {
                text: fixed(DARK),
                icon: fixed(DARK),
                over: fixed(DARK),
                middle: pale.into(),
                edge: faded(fixed(DARK), 0.12),
                title: fixed(DARK),
                dot: fixed(DARK),
            },
            WheelSkin::Dial => Inks {
                text: fixed(DARK),
                icon: blend(fixed(DARK), fixed(DIAL), 0.25),
                over: on_main,
                middle: fixed(DIAL).into(),
                edge: faded(fixed(DARK), 0.35),
                title: fixed(DARK),
                dot: self.main,
            },
        }
    }

    /// The slices, `count` of them, `over` the one under the pointer, in `bounds`.
    pub(super) fn paint(
        self,
        bounds: Bounds<Pixels>,
        count: usize,
        over: Option<usize>,
        window: &mut Window,
    ) {
        let pen = Pen {
            middle: bounds.center(),
            unit: bounds.size.width / (OUTER * 2.),
            count,
        };
        match self.skin {
            WheelSkin::Classic => {
                for ix in 0..count {
                    let color = if over == Some(ix) {
                        self.main
                    } else {
                        theme::overlay()
                    };
                    polygon(&pen.slice(ix), color, window);
                }
            }
            WheelSkin::Glass => self.glass(&pen, over, window),
            WheelSkin::Neon => self.neon(&pen, over, window),
            WheelSkin::Aurora | WheelSkin::Rainbow => self.hues(&pen, over, window),
            WheelSkin::Radar => self.radar(&pen, over, window),
            WheelSkin::Bubbles | WheelSkin::Petals => self.apart(&pen, over, window),
            WheelSkin::Line => self.line(&pen, over, window),
            WheelSkin::Vinyl => self.vinyl(&pen, over, window),
            WheelSkin::Gem => self.gem(&pen, over, window),
            WheelSkin::Dial => self.dial(&pen, over, window),
            WheelSkin::Halo => self.halo(&pen, over, window),
            WheelSkin::Prism => self.prism(&pen, over, window),
            WheelSkin::Orbit => self.orbit(&pen, over, window),
            WheelSkin::Hologram => self.hologram(&pen, over, window),
            WheelSkin::Silk => self.silk(&pen, over, window),
            WheelSkin::Relief => self.relief(&pen, over, window),
        }
    }

    fn glass(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let light = theme::text();
        for ix in 0..pen.count {
            let slice = pen.slice(ix);
            let fill = if over == Some(ix) {
                slope(160., faded(self.main, 0.95), faded(self.main, 0.62))
            } else {
                slope(160., faded(light, 0.16), faded(light, 0.03))
            };
            polygon(&slice, fill, window);
            pen.stroke(&slice, true, 1., faded(light, 0.22), window);
        }
    }

    fn neon(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        for ix in 0..pen.count {
            let slice = pen.sector(ix, INNER + 9., OUTER - 6., 5.);
            let on = over == Some(ix);
            if on {
                polygon(&slice, faded(self.main, 0.34), window);
            }
            let much = if on { 1.6 } else { 1. };
            for (width, part) in [(9., 0.07), (5., 0.16), (3., 0.28)] {
                let glow = faded(self.main, part * much);
                pen.stroke(&slice, true, width, glow, window);
            }
            let tube = blend(self.main, fixed(PALE), if on { 0.75 } else { 0.35 });
            pen.stroke(&slice, true, 1.4, tube, window);
        }
    }

    /// A color for each slice: all of one family, or the whole rainbow.
    fn hues(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let own = gpui::Hsla::from(self.main).h;
        let rainbow = self.skin == WheelSkin::Rainbow;
        for ix in 0..pen.count {
            let along = pen.part(ix);
            let on = over == Some(ix);
            let hue = if rainbow {
                theme::hue(along)
            } else {
                // There and back, so that the last is beside the first.
                theme::hue(own + 0.34 * (1. - (2. * along - 1.).abs()))
            };
            let slice = pen.sector(ix, INNER + 6., if on { OUTER } else { OUTER - 5. }, 2.);
            let (near, far) = if rainbow {
                (hue, blend(hue, fixed(PALE), if on { 0.05 } else { 0.38 }))
            } else if on {
                (blend(hue, fixed(PALE), 0.3), hue)
            } else {
                (faded(hue, 0.58), faded(hue, 0.10))
            };
            polygon(&slice, slope(200., near, far), window);
            if on {
                pen.stroke(&slice, true, 2., fixed(PALE), window);
            }
        }
    }

    fn radar(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        // The beam, and what it leaves behind.
        for step in 0..14_u8 {
            let back = f32::from(step) * 0.05;
            let beam = pen.wedge(-0.75 - back - 0.05, -0.75 - back, INNER, OUTER - 3.);
            let left = 0.30 * (1. - f32::from(step) / 14.);
            polygon(&beam, faded(self.main, left), window);
        }
        for radius in [INNER + 4., 96., 134., OUTER - 3.] {
            pen.stroke(
                &pen.circle(0., 0., radius),
                true,
                1.,
                faded(self.main, 0.42),
                window,
            );
        }
        for ix in 0..pen.count {
            pen.border(ix, INNER + 4., OUTER - 3., faded(self.main, 0.22), window);
        }
        if let Some(ix) = over {
            let slice = pen.sector(ix, INNER + 4., OUTER - 3., 0.);
            polygon(&slice, faded(self.main, 0.42), window);
            pen.stroke(&slice, true, 1.6, self.main, window);
        }
    }

    /// Bubbles, or the petals of a flower.
    fn apart(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let half = PI / pen.many();
        for ix in 0..pen.count {
            let on = over == Some(ix);
            let shape = |more: f32| {
                if self.skin == WheelSkin::Bubbles {
                    let far = f32::midpoint(OUTER, INNER);
                    let radius = (far * half.min(1.2).sin() - 3.).min(48.) + more;
                    let to = angle(ix, pen.count);
                    pen.circle(far * to.cos(), far * to.sin(), radius)
                } else {
                    pen.petal(ix, (half.min(1.) * 126.).min(66.) + more, OUTER - 4. + more)
                }
            };
            let more = if on { 4. } else { 0. };
            for (grown, part) in [(5., 0.05), (3., 0.08), (1.5, 0.10)] {
                polygon(&shape(more + grown), faded(fixed(NIGHT), part), window);
            }
            let fill = if on {
                slope(160., blend(self.main, fixed(PALE), 0.18), self.main)
            } else {
                slope(160., theme::overlay(), theme::frame_solid())
            };
            polygon(&shape(more), fill, window);
            let edge = if on { self.main } else { theme::line_strong() };
            pen.stroke(&shape(more), true, 1., edge, window);
        }
    }

    fn line(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        for ix in 0..pen.count {
            pen.border(ix, INNER + 14., OUTER - 16., theme::line_strong(), window);
        }
        pen.stroke(
            &pen.circle(0., 0., OUTER - 3.),
            true,
            1.5,
            theme::line_strong(),
            window,
        );
        if let Some(ix) = over {
            let (from, to) = pen.span(ix);
            polygon(
                &pen.wedge(from, to, INNER + 2., OUTER - 3.),
                faded(self.main, 0.12),
                window,
            );
            let edge = pen.wedge(from + 0.03, to - 0.03, OUTER - 8., OUTER - 2.);
            polygon(&edge, self.main, window);
        }
    }

    fn vinyl(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let pale = fixed(PALE);
        let mut radius = INNER + 8.;
        while radius < OUTER - 2. {
            pen.stroke(
                &pen.circle(0., 0., radius),
                true,
                1.,
                faded(pale, 0.07),
                window,
            );
            radius += 6.;
        }
        // The light on it, from two sides.
        for at in [-0.9, PI - 0.9] {
            for wide in [0.30, 0.18, 0.08] {
                let shine = pen.wedge(at - wide, at + wide, INNER + 4., OUTER - 2.);
                polygon(&shine, faded(pale, 0.045), window);
            }
        }
        if let Some(ix) = over {
            let slice = pen.sector(ix, INNER + 5., OUTER - 3., 1.);
            polygon(&slice, faded(self.main, 0.88), window);
        }
    }

    fn gem(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let (night, pale) = (fixed(NIGHT), fixed(PALE));
        for ix in 0..pen.count {
            let (from, to) = pen.span(ix);
            let middle = f32::midpoint(from, to);
            let tones = if over == Some(ix) {
                [blend(self.main, pale, 0.34), self.main]
            } else {
                [blend(night, self.main, 0.50), blend(night, self.main, 0.34)]
            };
            // Each is cut in two, flat between its corners.
            for ((a, b), tone) in [(from, middle), (middle, to)].into_iter().zip(tones) {
                let cut = [
                    pen.at(a, INNER + 6.),
                    pen.at(a, OUTER - 1.),
                    pen.at(b, OUTER - 1.),
                    pen.at(b, INNER + 6.),
                ];
                polygon(&cut, tone, window);
                pen.stroke(&cut, true, 1., faded(pale, 0.16), window);
            }
        }
    }

    fn dial(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let dark = fixed(DARK);
        if let Some(ix) = over {
            let slice = pen.sector(ix, INNER + 4., OUTER - 18., 1.);
            polygon(&slice, self.main, window);
        }
        for tick in 0..60_u8 {
            let at = TAU / 60. * f32::from(tick);
            let hour = tick.is_multiple_of(5);
            let (long, thick, part) = if hour {
                (12., 2.4, 0.85)
            } else {
                (6., 1., 0.45)
            };
            let line = [pen.at(at, OUTER - 4. - long), pen.at(at, OUTER - 4.)];
            pen.stroke(&line, false, thick, faded(dark, part), window);
        }
        pen.stroke(
            &pen.circle(0., 0., OUTER - 1.),
            true,
            2.,
            faded(dark, 0.55),
            window,
        );
    }

    /// The color `along` the way from the main one round to another and back, both of a family.
    fn sheen(self, along: f32, reach: f32) -> Rgba {
        let own = gpui::Hsla::from(self.main).h;
        let there = 1. - (2. * along.rem_euclid(1.) - 1.).abs();
        theme::hue(own + reach * there)
    }

    /// Light spilling from the edge of `shape`.
    fn bloom(self, pen: &Pen, shape: &[Point<Pixels>], window: &mut Window) {
        for (width, part) in [(16., 0.05), (11., 0.08), (7., 0.12), (3.5, 0.18)] {
            pen.stroke(shape, true, width, faded(self.main, part), window);
        }
    }

    /// Tiles that float apart, the one pointed at drawn out and alight.
    fn halo(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        for ix in (0..pen.count).filter(|ix| over != Some(*ix)) {
            let tile = pen.tile(ix, INNER + 8., OUTER - 9., 3.5, 13.);
            for (width, part) in [(7., 0.05), (3.5, 0.08)] {
                pen.stroke(&tile, true, width, faded(fixed(NIGHT), part), window);
            }
            let fill = slope(160., theme::overlay(), theme::frame_solid());
            polygon(&tile, fill, window);
            pen.stroke(&tile, true, 1., theme::line_strong(), window);
        }
        if let Some(ix) = over {
            let tile = pen.tile(ix, INNER + 8., OUTER - 5., 2.5, 14.);
            self.bloom(pen, &tile, window);
            let light = blend(self.main, fixed(PALE), 0.24);
            polygon(&tile, slope(160., light, self.main), window);
            pen.stroke(&tile, true, 1., faded(fixed(PALE), 0.45), window);
        }
    }

    /// A pane of glass whose rim splits the light into its colors.
    fn prism(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        const PARTS: u8 = 60;
        let light = theme::text();
        for part in 0..PARTS {
            let (from, along) = (f32::from(part), f32::from(part) / f32::from(PARTS));
            let step = TAU / f32::from(PARTS);
            // Each goes a little under the next, or the seams would show.
            let rim = pen.wedge(from * step, (from + 1.3) * step, OUTER - 3.5, OUTER);
            polygon(&rim, self.sheen(along * 2., 0.5), window);
        }
        for ix in 0..pen.count {
            let tile = pen.tile(ix, INNER + 7., OUTER - 10., 2., 11.);
            if over == Some(ix) {
                let far = blend(self.main, self.sheen(0.5, 0.22), 0.8);
                self.bloom(pen, &tile, window);
                polygon(&tile, slope(135., self.main, far), window);
                pen.stroke(&tile, true, 1., faded(fixed(PALE), 0.6), window);
            } else {
                let fill = slope(160., faded(light, 0.10), faded(light, 0.02));
                polygon(&tile, fill, window);
                pen.stroke(&tile, true, 1., faded(light, 0.10), window);
            }
        }
    }

    /// A light on its way round, with a tail, that stops by the slice pointed at.
    fn orbit(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        const TAIL: u8 = 40;
        const PATH: f32 = OUTER - 9.;
        let pale = fixed(PALE);
        if let Some(ix) = over {
            let tile = pen.tile(ix, INNER + 8., OUTER - 19., 4., 14.);
            let fill = slope(160., faded(self.main, 0.50), faded(self.main, 0.20));
            polygon(&tile, fill, window);
            pen.stroke(&tile, true, 1., faded(self.main, 0.65), window);
        }
        let ring = pen.circle(0., 0., PATH);
        pen.stroke(&ring, true, 1., faded(self.main, 0.28), window);
        let head = over.map_or(-0.9, |ix| angle(ix, pen.count));
        for step in 0..TAIL {
            let back = f32::from(step) * 0.05;
            let left = 1. - f32::from(step) / f32::from(TAIL);
            let wide = 0.4 + 1.6 * left;
            let bit = pen.wedge(head - back - 0.05, head - back, PATH - wide, PATH + wide);
            polygon(&bit, faded(self.main, left * left), window);
        }
        let (x, y) = (PATH * head.cos(), PATH * head.sin());
        for (radius, part) in [(9., 0.12), (6.5, 0.24), (4.5, 0.55)] {
            polygon(&pen.circle(x, y, radius), faded(self.main, part), window);
        }
        polygon(&pen.circle(x, y, 2.6), pale, window);
    }

    /// Lines of light, its two colors a little apart.
    fn hologram(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let (near, far) = (self.main, self.sheen(0.5, 0.28));
        let mut y = 6. - OUTER;
        while y < OUTER - 4. {
            let half = (OUTER.powi(2) - y.powi(2)).max(0.).sqrt() - 1.;
            let line = [pen.off(-half, y), pen.off(half, y)];
            pen.stroke(&line, false, 1., faded(near, 0.10), window);
            y += 5.;
        }
        for ix in 0..pen.count {
            let on = over == Some(ix);
            let tile = |pen: &Pen| pen.tile(ix, INNER + 8., OUTER - 6., 3., 8.);
            if on {
                let fill = slope(120., faded(near, 0.52), faded(far, 0.40));
                polygon(&tile(pen), fill, window);
            }
            let (apart, part) = if on { (1.8, 0.95) } else { (1.1, 0.50) };
            for (off, color) in [(-apart, near), (apart, far)] {
                let edge = tile(&pen.moved(off, 0.));
                pen.stroke(&edge, true, 1.2, faded(color, part), window);
            }
        }
    }

    /// One color running into another all the way round.
    fn silk(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        const PARTS: u8 = 72;
        let (night, pale) = (fixed(NIGHT), fixed(PALE));
        for part in 0..PARTS {
            let (from, along) = (f32::from(part), f32::from(part) / f32::from(PARTS));
            let step = TAU / f32::from(PARTS);
            let color = blend(night, self.sheen(along, 0.30), 0.52);
            let ray = pen.wedge(from * step, (from + 1.3) * step, INNER, OUTER - 1.);
            polygon(&ray, color, window);
        }
        // Darker towards the middle.
        for step in 0..36_u8 {
            let shade = pen.circle(0., 0., INNER + 4. + f32::from(step) * 2.6);
            polygon(&shade, faded(night, 0.022), window);
        }
        for ix in 0..pen.count {
            pen.border(ix, INNER + 14., OUTER - 12., faded(pale, 0.16), window);
        }
        if let Some(ix) = over {
            let tile = pen.tile(ix, INNER + 8., OUTER - 6., 3., 14.);
            for (width, part) in [(12., 0.06), (7., 0.10), (3., 0.16)] {
                pen.stroke(&tile, true, width, faded(pale, part), window);
            }
            polygon(&tile, slope(160., pale, faded(pale, 0.84)), window);
        }
    }

    /// Raised from the wheel, and pressed into it by the pointer.
    fn relief(self, pen: &Pen, over: Option<usize>, window: &mut Window) {
        let (night, pale) = (fixed(NIGHT), fixed(PALE));
        let ground = theme::frame_solid();
        for ix in 0..pen.count {
            let tile = |pen: &Pen| pen.tile(ix, INNER + 9., OUTER - 9., 4., 14.);
            if over == Some(ix) {
                let deep = blend(self.main, night, 0.28);
                polygon(&tile(pen), slope(135., deep, self.main), window);
                pen.stroke(&tile(pen), true, 1., faded(night, 0.35), window);
                continue;
            }
            for (off, part) in [(4., 0.07), (3., 0.10), (1.8, 0.14)] {
                polygon(&tile(&pen.moved(off, off)), faded(night, part), window);
            }
            for (off, part) in [(2., 0.05), (1., 0.10)] {
                polygon(&tile(&pen.moved(-off, -off)), faded(pale, part), window);
            }
            let (light, dark) = (blend(ground, pale, 0.07), blend(ground, night, 0.10));
            polygon(&tile(pen), slope(135., light, dark), window);
        }
    }
}

fn slope(turned: f32, from: Rgba, to: Rgba) -> Background {
    linear_gradient(
        turned,
        linear_color_stop(from, 0.),
        linear_color_stop(to, 1.),
    )
}

fn polygon(points: &[Point<Pixels>], with: impl Into<Background>, window: &mut Window) {
    let mut path = PathBuilder::fill();
    path.add_polygon(points, true);
    if let Ok(path) = path.build() {
        window.paint_path(path, with);
    }
}

/// Draws in units of the wheel at 100%, from its middle.
struct Pen {
    middle: Point<Pixels>,
    unit: Pixels,
    count: usize,
}

type Points = Vec<Point<Pixels>>;

impl Pen {
    #[expect(clippy::cast_precision_loss, reason = "a few slices")]
    const fn many(&self) -> f32 {
        self.count as f32
    }

    /// How far round the wheel slice `ix` is, from 0 to 1.
    #[expect(clippy::cast_precision_loss, reason = "a few slices")]
    fn part(&self, ix: usize) -> f32 {
        ix as f32 / self.many()
    }

    fn at(&self, angle: f32, radius: f32) -> Point<Pixels> {
        point(
            self.middle.x + self.unit * (radius * angle.cos()),
            self.middle.y + self.unit * (radius * angle.sin()),
        )
    }

    /// The angles slice `ix` begins and ends at.
    fn span(&self, ix: usize) -> (f32, f32) {
        let half = PI / self.many();
        let middle = angle(ix, self.count);
        (middle - half, middle + half)
    }

    /// A part of a ring, `apart` from those beside it, as much at both radiuses.
    fn sector(&self, ix: usize, inner: f32, outer: f32, apart: f32) -> Points {
        let (from, to) = self.span(ix);
        let arc = |radius: f32| {
            let gap = if self.count > 1 { apart / radius } else { 0. };
            self.arc(from + gap, to - gap, radius)
        };
        let mut points = arc(outer);
        points.extend(arc(inner).into_iter().rev());
        points
    }

    fn slice(&self, ix: usize) -> Points {
        self.sector(ix, INNER + 6., OUTER, 2.)
    }

    /// The same, its middle elsewhere.
    fn moved(&self, x: f32, y: f32) -> Self {
        Self {
            middle: self.off(x, y),
            unit: self.unit,
            count: self.count,
        }
    }

    fn off(&self, x: f32, y: f32) -> Point<Pixels> {
        point(self.middle.x + self.unit * x, self.middle.y + self.unit * y)
    }

    /// A [`Self::sector`] with round corners.
    fn tile(&self, ix: usize, inner: f32, outer: f32, apart: f32, round: f32) -> Points {
        let (from, to) = self.span(ix);
        let gap = |radius: f32| if self.count > 1 { apart / radius } else { 0. };
        // On the side it begins (or ends) at, `radius` out and `along` further into it.
        let begins = |radius: f32, along: f32| (from + gap(radius) + along / radius, radius);
        let ends = |radius: f32, along: f32| (to - gap(radius) - along / radius, radius);
        // Narrow at the middle, where a corner takes half of its width at most.
        let small = round.min((to - from) * inner / 2. - apart).max(0.);
        let bend = |points: &mut Points, a: (f32, f32), corner: (f32, f32), b: (f32, f32)| {
            let [a, corner, b] = [a, corner, b].map(|(angle, radius)| self.at(angle, radius));
            for step in 1..6_u8 {
                let t = f32::from(step) / 6.;
                let mix = |a: Pixels, c: Pixels, b: Pixels| {
                    a * ((1. - t) * (1. - t)) + c * (2. * t * (1. - t)) + b * (t * t)
                };
                points.push(point(mix(a.x, corner.x, b.x), mix(a.y, corner.y, b.y)));
            }
        };
        let mut points = self.arc(begins(outer, round).0, ends(outer, round).0, outer);
        bend(
            &mut points,
            ends(outer, round),
            ends(outer, 0.),
            ends(outer - round, 0.),
        );
        points.push(self.at(ends(outer - round, 0.).0, outer - round));
        points.push(self.at(ends(inner + small, 0.).0, inner + small));
        bend(
            &mut points,
            ends(inner + small, 0.),
            ends(inner, 0.),
            ends(inner, small),
        );
        let near = self.arc(begins(inner, small).0, ends(inner, small).0, inner);
        points.extend(near.into_iter().rev());
        bend(
            &mut points,
            begins(inner, small),
            begins(inner, 0.),
            begins(inner + small, 0.),
        );
        points.push(self.at(begins(inner + small, 0.).0, inner + small));
        points.push(self.at(begins(outer - round, 0.).0, outer - round));
        bend(
            &mut points,
            begins(outer - round, 0.),
            begins(outer, 0.),
            begins(outer, round),
        );
        points
    }

    fn wedge(&self, from: f32, to: f32, inner: f32, outer: f32) -> Points {
        let mut points = self.arc(from, to, outer);
        points.extend(self.arc(from, to, inner).into_iter().rev());
        points
    }

    fn arc(&self, from: f32, to: f32, radius: f32) -> Points {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most the few steps of a whole turn"
        )]
        let steps = ((to - from).abs() * 24.).ceil().clamp(1., 152.) as u16;
        (0..=steps)
            .map(|step| {
                let along = f32::from(step) / f32::from(steps);
                self.at(from + (to - from) * along, radius)
            })
            .collect()
    }

    fn circle(&self, x: f32, y: f32, radius: f32) -> Points {
        let there = Self {
            middle: point(self.middle.x + self.unit * x, self.middle.y + self.unit * y),
            unit: self.unit,
            count: self.count,
        };
        there.arc(-FRAC_PI_2, TAU - FRAC_PI_2, radius)
    }

    /// Round and wide outside, narrow at the middle.
    fn petal(&self, ix: usize, half: f32, outer: f32) -> Points {
        const STEPS: u8 = 28;
        let turn = angle(ix, self.count);
        let (from, long) = (INNER + 2., outer - INNER - 2.);
        let side = |step: u8, sign: f32| {
            let along = f32::from(step) / f32::from(STEPS);
            // Closer together at both ends, where it bends.
            let along = 0.5 - 0.5 * (along * PI).cos();
            let wide = half * (1. - (2. * along.powf(1.5) - 1.).powi(4)).max(0.).sqrt();
            let radius = from + long * along;
            let off = (sign * wide * (0.35 + 0.65 * along)).atan2(radius);
            self.at(turn + off, radius)
        };
        let mut points: Points = (0..=STEPS).map(|step| side(step, -1.)).collect();
        points.extend((0..STEPS).rev().map(|step| side(step, 1.)));
        points
    }

    /// The line between slice `ix` and the one before it.
    fn border(&self, ix: usize, inner: f32, outer: f32, color: Rgba, window: &mut Window) {
        if self.count > 1 {
            let (from, _) = self.span(ix);
            let line = [self.at(from, inner), self.at(from, outer)];
            self.stroke(&line, false, 1., color, window);
        }
    }

    fn stroke(
        &self,
        points: &[Point<Pixels>],
        closed: bool,
        width: f32,
        color: Rgba,
        window: &mut Window,
    ) {
        let mut outline = PathBuilder::stroke((self.unit * width).max(px(0.5)));
        outline.add_polygon(points, closed);
        if let Ok(drawn) = outline.build() {
            window.paint_path(drawn, color);
        }
    }
}
