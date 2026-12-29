// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The logo drawn live: a head with two eyes, a mask and a mouth, in
//! the shapes, eyes and colors the user picks. The geometry is that of `BuzzAgent`'s logo
//! (`marca.js`), in units of a 64 by 64 box: what the eyes look at, the head turns to.

use std::f32::consts::{PI, TAU};

use gpui::{
    Background, Bounds, IntoElement, PathBuilder, Pixels, Point, Rgba, Styled as _, Window, canvas,
    linear_color_stop, linear_gradient, point, px, size,
};

/// The outline of the head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub enum Shape {
    Hex,
    Circle,
    Squircle,
    Diamond,
    Ghost,
    Blob,
    Pebble,
    Cloud,
    Drop,
    Clover,
    Flower,
    Star,
    Burst,
    Heart,
}

/// How the eyes are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub enum Eyes {
    Pill,
    Oval,
    Round,
    Happy,
    Line,
    Pixel,
}

/// What the logo looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The head's outline.
    pub shape: Shape,
    /// Its eyes.
    pub eyes: Eyes,
    /// The head's color.
    pub head: Rgba,
    /// The eyes' color.
    pub ink: Rgba,
    /// The mask around the eyes, in its color.
    pub mask: Option<Rgba>,
    /// The mouth, in its color.
    pub mouth: Option<Rgba>,
}

/// Where it looks (-1 to 1 each way), how open its eyes are, and how it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    /// Right and down are positive.
    pub look: (f32, f32),
    /// The left eye and the right one; 1 is open.
    pub open: [f32; 2],
    /// How far it leans, in degrees.
    pub tilt: f32,
    /// How much bigger it is than at rest.
    pub grow: f32,
    /// How far below its place it is, in the box's units.
    pub drop: f32,
    /// How much it is stretched, standing on its base.
    pub stretch: (f32, f32),
}

impl Default for Face {
    fn default() -> Self {
        Self {
            look: (0., 0.),
            open: [1.; 2],
            tilt: 0.,
            grow: 1.,
            drop: 0.,
            stretch: (1., 1.),
        }
    }
}

type Pt = (f32, f32);

/// How many points an outline has.
const POINTS: usize = 72;

fn polar(r: impl Fn(f32) -> f32, sx: f32, sy: f32) -> Vec<Pt> {
    (0..POINTS)
        .map(|i| {
            let a = i as f32 * TAU / POINTS as f32;
            let r = r(a);
            (32. + a.cos() * r * sx, 32. + a.sin() * r * sy)
        })
        .collect()
}

/// The outline of what `inside` says is in the figure: each ray goes out until it leaves it.
fn ray(inside: impl Fn(f32, f32) -> bool) -> Vec<Pt> {
    (0..POINTS)
        .map(|i| {
            let a = i as f32 * TAU / POINTS as f32;
            let (dx, dy) = (a.cos(), a.sin());
            let steps = (0_u8..128)
                .find(|&n| {
                    let r = (f32::from(n) + 1.) * 0.25;
                    !inside(32. + dx * r, 32. + dy * r)
                })
                .unwrap_or(128);
            let r = f32::from(steps) * 0.25;
            (32. + dx * r, 32. + dy * r)
        })
        .collect()
}

/// A polygon with round corners: every corner grown by a circle.
fn rounded(corners: &[Pt], by: f32) -> Vec<Pt> {
    let n = corners.len();
    let mut out = Vec::with_capacity(n * 7);
    for i in 0..n {
        let (x, y) = corners[i];
        let (ax, ay) = corners[(i + n - 1) % n];
        let (bx, by_) = corners[(i + 1) % n];
        let from = (y - ay).atan2(x - ax) - PI / 2.;
        let to = (by_ - y).atan2(bx - x) - PI / 2.;
        let turn = (to - from).rem_euclid(TAU);
        for k in 0_u8..=6 {
            let a = from + turn * f32::from(k) / 6.;
            out.push((x + a.cos() * by, y + a.sin() * by));
        }
    }
    out
}

/// The head's outline, and the height its eyes are at.
fn outline(shape: Shape) -> (Vec<Pt>, f32) {
    let near = |x: f32, y: f32, cx: f32, cy: f32, r: f32| (x - cx).hypot(y - cy) <= r;
    match shape {
        Shape::Hex => (
            rounded(
                &[
                    (32., 17.),
                    (46., 23.5),
                    (46., 39.5),
                    (32., 46.),
                    (18., 39.5),
                    (18., 23.5),
                ],
                7.5,
            ),
            30.5,
        ),
        Shape::Circle => (polar(|_| 19.5, 1., 1.), 32.),
        Shape::Squircle => (
            polar(
                |a| 19. / (a.cos().abs().powi(4) + a.sin().abs().powi(4)).powf(0.25),
                1.,
                1.,
            ),
            32.,
        ),
        Shape::Diamond => (
            rounded(&[(32., 12.), (52., 32.), (32., 52.), (12., 32.)], 3.5),
            32.,
        ),
        Shape::Ghost => (
            ray(|x, y| {
                let bottom = 49. + 1.75 * (PI * (49.5 - x) / 5.8).sin();
                (y <= 32. && near(x, y, 32., 32., 17.5))
                    || (y > 32. && (14.5..=49.5).contains(&x) && y <= bottom)
            }),
            31.,
        ),
        Shape::Blob => (
            polar(
                |a| 19.2 * (1. + 0.055 * (3. * a + 0.5).cos() + 0.035 * (2. * a).sin()),
                1.,
                1.,
            ),
            32.,
        ),
        Shape::Pebble => (
            polar(
                |a| 19. * (1. + 0.09 * (2. * a + 0.9).cos() + 0.045 * (3. * a + 2.1).cos()),
                1.08,
                0.92,
            ),
            33.,
        ),
        Shape::Cloud => (
            ray(|x, y| {
                near(x, y, 23., 37., 10.5)
                    || near(x, y, 33., 28.5, 13.)
                    || near(x, y, 43., 36., 10.)
                    || ((22. ..=44.).contains(&x) && (34. ..=47.).contains(&y))
            }),
            35.,
        ),
        Shape::Drop => (
            ray(|x, y| {
                if y >= 38.5 {
                    near(x, y, 32., 38.5, 18.5)
                } else {
                    y >= 11. && (x - 32.).abs() <= 18.5 * ((y - 11.) / 27.5).powf(0.62)
                }
            }),
            36.,
        ),
        Shape::Clover => (
            polar(|a| 16.8 + 4.4 * (4. * a + PI / 4.).cos(), 1., 1.),
            32.,
        ),
        Shape::Flower => (polar(|a| 17.2 + 3. * (6. * a).cos(), 1., 1.), 32.),
        Shape::Star => (
            polar(
                |a| 13.6 + 9. * f32::midpoint(1., (4. * a).cos()).powf(2.4),
                1.,
                1.,
            ),
            32.,
        ),
        Shape::Burst => (polar(|a| 17.6 + 2.4 * (9. * a).cos(), 1., 1.), 32.),
        Shape::Heart => (
            (0..POINTS)
                .map(|i| {
                    let t = i as f32 * TAU / POINTS as f32;
                    let x = 16. * t.sin().powi(3);
                    let y =
                        13. * t.cos() - 5. * (2. * t).cos() - 2. * (3. * t).cos() - (4. * t).cos();
                    (32. + x * 1.22, 30.5 - y * 1.2)
                })
                .collect(),
            31.,
        ),
    }
}

/// The mask's width and height on a head, and the height of the mouth under it.
const fn face_of(shape: Shape) -> (f32, f32, f32) {
    match shape {
        Shape::Hex => (44., 29., 19.),
        Shape::Circle => (39., 25., 17.),
        Shape::Squircle => (40., 26., 17.),
        Shape::Diamond => (35., 21., 15.),
        Shape::Ghost => (36., 24., 16.),
        Shape::Blob => (38., 24., 16.),
        Shape::Pebble => (38., 22., 15.),
        Shape::Cloud => (37., 19., 12.),
        Shape::Drop => (36., 23., 16.),
        Shape::Flower => (32., 19., 12.),
        Shape::Clover | Shape::Star => (31., 19., 13.),
        Shape::Burst => (34., 21., 14.),
        Shape::Heart => (34., 18., 13.),
    }
}

/// How light a color is, 0 to 1.
#[must_use]
pub fn lightness(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn darker(c: Rgba, k: f32) -> Rgba {
    if lightness(c) < 0.12 {
        // A near-black head's side is lighter instead, so that it shows on a dark window.
        let up = 0.28 * (1.2 - k);
        return Rgba {
            r: c.r + up,
            g: c.g + up,
            b: c.b + up,
            a: 1.,
        };
    }
    Rgba {
        r: c.r * k,
        g: c.g * k,
        b: c.b * k,
        a: 1.,
    }
}

fn lighter(c: Rgba, by: f32) -> Rgba {
    Rgba {
        r: c.r + (1. - c.r) * by,
        g: c.g + (1. - c.g) * by,
        b: c.b + (1. - c.b) * by,
        a: 1.,
    }
}

/// Where the 64 by 64 box is on the window: `grow` and `center` are the head's place in it.
#[derive(Clone, Copy)]
struct Place {
    origin: Point<Pixels>,
    unit: f32,
    center: f32,
    grow: (f32, f32),
    drop: f32,
}

impl Place {
    fn at(self, (x, y): Pt) -> Point<Pixels> {
        // It stands on its base, at 55 of the box.
        let (x, y) = (
            32. + (x - 32.) * self.grow.0,
            55. + (y - 55.) * self.grow.1 + self.drop,
        );
        point(
            self.origin.x + px(x * self.unit),
            self.origin.y + px((self.center - 32. + y) * self.unit),
        )
    }

    fn fill(self, points: &[Pt], color: impl Into<Background>, window: &mut Window) {
        let points: Vec<_> = points.iter().map(|&p| self.at(p)).collect();
        let mut path = PathBuilder::fill();
        path.add_polygon(&points, true);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    fn line(self, points: &[Pt], close: bool, width: f32, color: Rgba, window: &mut Window) {
        let points: Vec<_> = points.iter().map(|&p| self.at(p)).collect();
        let mut path = PathBuilder::stroke(px(width * self.unit * self.grow.0));
        path.add_polygon(&points, close);
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

/// An outline `by` inside another.
fn inside(points: &[Pt], by: f32) -> Vec<Pt> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[(i + n - 1) % n], points[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(0.001);
            (points[i].0 - dy / len * by, points[i].1 + dx / len * by)
        })
        .collect()
}

/// A box with round corners as an outline, for what is drawn as a path.
fn round_box(cx: f32, cy: f32, w: f32, h: f32, r: f32) -> Vec<Pt> {
    // Its corners never meet: between two in one place there is no side to round.
    let r = r.min(w * 0.499).min(h * 0.499);
    let (x, y) = (w / 2. - r, h / 2. - r);
    rounded(
        &[
            (cx - x, cy - y),
            (cx + x, cy - y),
            (cx + x, cy + y),
            (cx - x, cy + y),
        ],
        r,
    )
}

fn eye(kind: Eyes, open: f32) -> Vec<Pt> {
    let oval = |rx: f32, ry: f32| -> Vec<Pt> {
        (0..32)
            .map(|i| {
                let a = i as f32 * TAU / 32.;
                (a.cos() * rx, a.sin() * ry)
            })
            .collect()
    };
    match kind {
        Eyes::Pill => round_box(0., 0., 6.2, 11. * open, 3.1),
        Eyes::Oval => oval(3.6, 5.4 * open),
        Eyes::Round => oval(4.6, 4.6 * open),
        Eyes::Line => round_box(0., 0., 9.2, 3.2 * open, 1.6),
        Eyes::Pixel => round_box(0., 0., 7., 7. * open, 1.2),
        Eyes::Happy => {
            // An arc 3.2 thick: out along its top and back along its bottom.
            let arc = |t: f32| (-4.2 + 8.4 * t, 2. - 2. * t * (1. - t) * (2. + 5.5 * open));
            let edge = |n: u8, by: f32| {
                let (x, y) = arc(f32::from(n) / 14.);
                let (nx, ny) = (x * 0.16, -1_f32);
                let len = nx.hypot(ny);
                (x + nx / len * by, y + ny / len * by)
            };
            (0..=14)
                .map(|n| edge(n, 1.6))
                .chain((0..=14).rev().map(|n| edge(n, -1.6)))
                .collect()
        }
    }
}

const fn white(a: f32) -> Rgba {
    Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a,
    }
}

/// Draws the logo in `bounds`.
pub fn paint(bounds: Bounds<Pixels>, look: &Look, face: Face, window: &mut Window) {
    let side = f32::from(bounds.size.width.min(bounds.size.height));
    let mut place = Place {
        origin: bounds.origin,
        unit: side / 64.,
        center: 32.,
        grow: (1., 1.),
        drop: 0.,
    };
    let grow = face.grow;
    // About its own middle.
    place.drop = (55. - 32.) * (grow - 1.);
    place.grow = (grow * face.stretch.0, grow * face.stretch.1);
    place.drop += face.drop * grow;
    // Bigger eyes in a small logo, or they are lost.
    paint_head(place, look, face, side * grow <= 32., window);
}

fn paint_head(place: Place, look: &Look, face: Face, tiny: bool, window: &mut Window) {
    const SCALE: f32 = 1.25;
    let head = look.head;
    let (points, eye_y) = outline(look.shape);
    let (sin, cos) = face.tilt.to_radians().sin_cos();
    let turned: Vec<Pt> = points
        .iter()
        .map(|&(x, y)| {
            let (x, y) = (x - 32., y - 32.);
            (32. + x * cos - y * sin, 32. + x * sin + y * cos)
        })
        .collect();
    let (yaw, pitch) = (face.look.0.clamp(-1., 1.), face.look.1.clamp(-1., 1.));
    let (sx, sy) = (1. - 0.18 * yaw.abs(), 1. - 0.11 * pitch.abs());
    let (fx, fy) = (yaw * 1.8, pitch * 1.3);
    let put = |(x, y): Pt, ox: f32, oy: f32| {
        (
            32. + ((x - 32.) * sx + ox) * SCALE,
            32. + ((y - 32.) * sy + oy) * SCALE,
        )
    };
    // The body behind the face, which gives it depth.
    let (bx, by) = (-yaw * 4.4, -pitch * 3.2 + 1.8 * (1. - pitch.abs()));
    for i in (1_u8..=5).rev() {
        let k = f32::from(i) / 5.;
        let at: Vec<Pt> = turned
            .iter()
            .map(|&p| put(p, fx + bx * k, fy + by * k))
            .collect();
        place.fill(&at, darker(head, if i == 5 { 0.5 } else { 0.62 }), window);
    }
    let front: Vec<Pt> = turned.iter().map(|&p| put(p, fx, fy)).collect();
    // The shell: light at the top left, the head's color past the middle, darker at the end. Two
    // colors at most in a gradient, so the light is one of its own over the rest.
    let dark = lightness(head) < 0.28;
    let (top, middle) = if dark { (0.38, 0.14) } else { (0.22, 0.04) };
    let low = Rgba {
        r: head.r * 0.78,
        g: head.g * 0.78,
        b: head.b * 0.78,
        a: 1.,
    };
    place.fill(
        &front,
        linear_gradient(
            157.,
            linear_color_stop(lighter(head, middle), 0.46),
            linear_color_stop(low, 1.),
        ),
        window,
    );
    place.fill(
        &front,
        linear_gradient(
            157.,
            linear_color_stop(white((top - middle) / (1. - middle)), 0.),
            linear_color_stop(white(0.), 0.46),
        ),
        window,
    );
    let edge = if tiny { 1.7 } else { 0.9 };
    let rim = if dark {
        Rgba {
            r: 0.88,
            g: 0.92,
            b: 1.,
            a: 0.44,
        }
    } else {
        Rgba {
            r: 0.11,
            g: 0.09,
            b: 0.18,
            a: 0.23,
        }
    };
    place.line(&inside(&front, edge / 2.), true, edge, rim, window);
    paint_shade(place, &front, (yaw, pitch), window);
    if look.shape == Shape::Hex || look.mask.is_some() || look.mouth.is_some() {
        paint_flat_face(place, look, face, tiny, eye_y, window);
        return;
    }
    let gap = if tiny { 7. } else { 6.5 } * (1. - 0.28 * yaw.abs());
    let (ex, ey) = (32. + yaw * 3., eye_y + pitch * 1.8);
    for (ix, side) in [-1_f32, 1.].into_iter().enumerate() {
        let k = if tiny { 1.2 } else { 1. } * SCALE * (1. - 0.16 * (yaw * side).max(0.));
        let (cx, cy) = put((ex + gap * side, ey), fx, fy);
        let at: Vec<Pt> = eye(look.eyes, face.open[ix].clamp(0.08, 1.))
            .into_iter()
            .map(|(x, y)| (cx + x * k, cy + y * k))
            .collect();
        place.fill(&at, look.ink, window);
    }
}

/// The side of `front` it turns away from, `(yaw, pitch)`, is in the shade.
fn paint_shade(place: Place, front: &[Pt], (yaw, pitch): Pt, window: &mut Window) {
    let far = 95. / 255. * yaw.abs().max(pitch.abs());
    if far > 0.02 {
        let shade = |a: f32| Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a,
        };
        place.fill(
            front,
            linear_gradient(
                (yaw * 26.)
                    .atan2(-pitch * 22.)
                    .to_degrees()
                    .rem_euclid(360.),
                linear_color_stop(shade(far), 0.),
                linear_color_stop(shade(0.), 0.6),
            ),
            window,
        );
    }
}

/// The mask, the mouth and the eyes on it, on one plane that turns with the head.
fn paint_flat_face(
    place: Place,
    look: &Look,
    face: Face,
    tiny: bool,
    eye_y: f32,
    window: &mut Window,
) {
    const SCALE: f32 = 1.25;
    let (yaw, pitch) = (face.look.0.clamp(-1., 1.), face.look.1.clamp(-1., 1.));
    let (sx, sy) = (1. - 0.18 * yaw.abs(), 1. - 0.11 * pitch.abs());
    let (sin, cos) = face.tilt.to_radians().sin_cos();
    let up = match look.shape {
        Shape::Cloud if look.mouth.is_some() => -2.5,
        Shape::Flower if look.mouth.is_some() => -1.,
        _ => 0.,
    } + (eye_y - 32.) * SCALE;
    let put = |points: Vec<Pt>| -> Vec<Pt> {
        points
            .into_iter()
            .map(|(x, y)| {
                let y = y + up;
                (
                    32. + yaw * 1.8 * SCALE + (x * cos - y * sin) * sx,
                    32. + pitch * 1.3 * SCALE + (x * sin + y * cos) * sy,
                )
            })
            .collect()
    };
    let (w, h, mouth_y) = face_of(look.shape);
    if let Some(mask) = look.mask {
        let more = if tiny { 2. } else { 0. };
        let shape = put(round_box(0., 0., w + more, h + more, h * 0.45));
        place.fill(
            &shape,
            linear_gradient(
                180.,
                linear_color_stop(mask, 0.),
                linear_color_stop(lighter(mask, 0.055), 1.),
            ),
            window,
        );
        place.line(&shape, true, 1., white(0.19), window);
    }
    if let Some(mouth) = look.mouth {
        let y = if look.mask.is_some() {
            mouth_y
        } else {
            mouth_y.min(12.)
        };
        let width = if tiny { 2.6 } else { 2. };
        // Its ends are round: a dot on each, and on the corner.
        let corners = [(-5., y), (0., y + 2.), (5., y)];
        place.line(&put(corners.to_vec()), false, width, mouth, window);
        for (cx, cy) in corners {
            place.fill(&put(round_box(cx, cy, width, width, width)), mouth, window);
        }
    }
    let fit = if look.mask.is_some() {
        (w / 36.).min(h / 21.).min(1.)
    } else {
        1.
    };
    let k = SCALE * fit * if tiny { 1.15 } else { 1. };
    for (ix, side) in [-1_f32, 1.].into_iter().enumerate() {
        let gap = if tiny { 7. } else { 6.5 };
        let (cx, cy) = ((side * gap * SCALE + yaw * 3.) * fit, pitch * 2.);
        let at = eye(look.eyes, face.open[ix].clamp(0.08, 1.))
            .into_iter()
            .map(|(x, y)| (cx + x * k, cy + y * k))
            .collect();
        place.fill(&put(at), look.ink, window);
    }
}

/// The logo as an element `side` wide and high.
pub fn logo(side: Pixels, look: Look, face: Face) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let square = Bounds::new(bounds.origin, size(side, side));
            paint(square, &look, face, window);
        },
    )
    .size(side)
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: [Shape; 14] = [
        Shape::Hex,
        Shape::Circle,
        Shape::Squircle,
        Shape::Diamond,
        Shape::Ghost,
        Shape::Blob,
        Shape::Pebble,
        Shape::Cloud,
        Shape::Drop,
        Shape::Clover,
        Shape::Flower,
        Shape::Star,
        Shape::Burst,
        Shape::Heart,
    ];

    /// Every outline is a figure around the middle that stays in its box, eyes included.
    #[test]
    fn every_shape_fits_its_box() {
        for shape in SHAPES {
            let (points, eye_y) = outline(shape);
            assert!(points.len() >= 24, "{shape:?}");
            for (x, y) in points {
                assert!((6.0..=58.0).contains(&x), "{shape:?} x {x}");
                assert!((6.0..=58.0).contains(&y), "{shape:?} y {y}");
            }
            assert!((30.0..=37.0).contains(&eye_y), "{shape:?}");
        }
    }
}
