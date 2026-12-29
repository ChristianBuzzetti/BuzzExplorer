// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A 2D canvas as the engine draws on one, over `tiny-skia`: paths, gradients, clips, shadows
//! and the blend modes it uses. What a context keeps as plain properties (colors, widths) comes
//! with each call; the path, the transform and the clip are kept here.
//!
//! What is drawn is written down first and painted when the pixels are asked for: in strips of
//! the canvas, each by one thread. He is hundreds of strokes a frame.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, IntRect, LineCap, LineJoin,
    LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, PixmapMut, PixmapPaint, PixmapRef,
    Point, RadialGradient, Shader, SpreadMode, Stroke, StrokeDash, SweepGradient, Transform,
};

/// What a fill or a stroke is painted with.
#[derive(Clone, Debug)]
pub(crate) enum Ink {
    Color([f32; 4]),
    /// 0 linear, 1 radial, 2 conic; its numbers, and its stops.
    Gradient(u8, Vec<f32>, Vec<(f32, [f32; 4])>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    pub(crate) alpha: f32,
    pub(crate) blend: BlendMode,
    /// The shadow's blur, in pixels of the canvas, and its color.
    pub(crate) shadow: Option<(f32, [f32; 4])>,
}

#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) width: f32,
    pub(crate) cap: LineCap,
    pub(crate) join: LineJoin,
    pub(crate) dash: Vec<f32>,
    pub(crate) offset: f32,
}

#[derive(Clone)]
struct State {
    transform: Transform,
    clip: Option<Arc<Clip>>,
}

/// Where can be drawn: inside `path` and what is around it.
struct Clip {
    around: Option<Arc<Self>>,
    /// `None`: nowhere.
    path: Option<Path>,
    rule: FillRule,
}

/// Something drawn, in pixels of the canvas.
enum Op<'a> {
    Clear(Path),
    Fill(Path, FillRule, Paint<'static>),
    /// One thinner than a pixel, before the transform; its paint is before it too.
    Hair(Path, Stroke, Transform, Paint<'static>),
    /// A shadow, made before the strips are painted.
    Shadow(Shadow, BlendMode, OnceLock<Option<Layer>>),
    Image(PixmapRef<'a>, Transform, PixmapPaint),
}

struct Step<'a> {
    op: Op<'a>,
    clip: Option<Arc<Clip>>,
    /// The first row it touches and the one after the last.
    rows: (f32, f32),
}

/// A shape to blur by `sigma` and color.
struct Shadow {
    path: Path,
    rule: FillRule,
    sigma: f32,
    color: [f32; 4],
    /// Of its layer: left, top, width and height.
    place: (f32, f32, f32, f32),
}

/// A drawing smaller than it is drawn, by `times`: a blur has nothing finer to lose.
struct Layer {
    pixels: Pixmap,
    times: f32,
}

/// As many as leave the processor to others.
fn painters() -> Option<&'static rayon_core::ThreadPool> {
    static POOL: OnceLock<Option<rayon_core::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let all = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        rayon_core::ThreadPoolBuilder::new()
            .num_threads((all / 2).clamp(1, 6))
            .thread_name(|n| format!("boberto-{n}"))
            .build()
            .ok()
    })
    .as_ref()
}

pub(crate) struct Canvas {
    pixels: Pixmap,
    /// Drawn but not painted yet.
    steps: Vec<Step<'static>>,
    state: State,
    saved: Vec<State>,
    path: PathBuilder,
    /// The last point and the start of the figure, before the transform.
    at: Option<(f32, f32)>,
    start: (f32, f32),
}

impl Canvas {
    #[expect(clippy::expect_used, reason = "one pixel can always be allocated")]
    pub(crate) fn new(width: u32, height: u32) -> Self {
        let pixels = Pixmap::new(width.clamp(1, 4096), height.clamp(1, 4096))
            .unwrap_or_else(|| Pixmap::new(1, 1).expect("a pixel"));
        Self {
            pixels,
            steps: Vec::new(),
            state: State {
                transform: Transform::identity(),
                clip: None,
            },
            saved: Vec::new(),
            path: PathBuilder::new(),
            at: None,
            start: (0., 0.),
        }
    }

    /// The pixels, with all that was drawn on them.
    pub(crate) fn pixels(&mut self) -> &mut Pixmap {
        let steps = std::mem::take(&mut self.steps);
        paint(&mut self.pixels, &steps);
        &mut self.pixels
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.pixels.width(), self.pixels.height())
    }

    fn step(&mut self, op: Op<'static>, rows: (f32, f32)) {
        let clip = self.state.clip.clone();
        self.steps.push(Step { op, clip, rows });
        // Drawn on for long and never looked at.
        if self.steps.len() > 4096 {
            self.pixels();
        }
    }

    pub(crate) fn save(&mut self) {
        self.saved.push(self.state.clone());
    }

    pub(crate) fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.state = state;
        }
    }

    pub(crate) const fn transform(&self) -> Transform {
        self.state.transform
    }

    pub(crate) const fn set_transform(&mut self, transform: Transform) {
        self.state.transform = transform;
    }

    pub(crate) fn multiply(&mut self, transform: Transform) {
        self.state.transform = self.state.transform.pre_concat(transform);
    }

    pub(crate) fn begin(&mut self) {
        self.path = PathBuilder::new();
        self.at = None;
    }

    fn to_pixels(&self, x: f32, y: f32) -> (f32, f32) {
        let mut p = Point::from_xy(x, y);
        self.state.transform.map_point(&mut p);
        (p.x, p.y)
    }

    pub(crate) fn move_to(&mut self, x: f32, y: f32) {
        let (px, py) = self.to_pixels(x, y);
        self.path.move_to(px, py);
        self.at = Some((x, y));
        self.start = (x, y);
    }

    pub(crate) fn line_to(&mut self, x: f32, y: f32) {
        if self.at.is_none() {
            return self.move_to(x, y);
        }
        let (px, py) = self.to_pixels(x, y);
        self.path.line_to(px, py);
        self.at = Some((x, y));
    }

    pub(crate) fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if self.at.is_none() {
            self.move_to(x1, y1);
        }
        let (a, b) = (self.to_pixels(x1, y1), self.to_pixels(x, y));
        self.path.quad_to(a.0, a.1, b.0, b.1);
        self.at = Some((x, y));
    }

    pub(crate) fn cubic_to(&mut self, p: [f32; 6]) {
        if self.at.is_none() {
            self.move_to(p[0], p[1]);
        }
        let a = self.to_pixels(p[0], p[1]);
        let b = self.to_pixels(p[2], p[3]);
        let c = self.to_pixels(p[4], p[5]);
        self.path.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
        self.at = Some((p[4], p[5]));
    }

    pub(crate) fn close(&mut self) {
        if self.at.is_some() {
            self.path.close();
            self.at = Some(self.start);
        }
    }

    /// An arc of an ellipse turned by `turn`, from angle `from` to `to`.
    pub(crate) fn ellipse(
        &mut self,
        (cx, cy): (f32, f32),
        (rx, ry): (f32, f32),
        turn: f32,
        (from, to): (f32, f32),
        back: bool,
    ) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        let mut sweep = to - from;
        if back {
            sweep = if sweep <= -TAU {
                -TAU
            } else {
                -(-sweep).rem_euclid(TAU)
            };
        } else {
            sweep = if sweep >= TAU {
                TAU
            } else {
                sweep.rem_euclid(TAU)
            };
        }
        let (sin, cos) = turn.sin_cos();
        let put = |x: f32, y: f32| (cx + x * cos - y * sin, cy + x * sin + y * cos);
        let on = |a: f32| put(rx * a.cos(), ry * a.sin());
        let first = on(from);
        if self.at.is_some() {
            self.line_to(first.0, first.1);
        } else {
            self.move_to(first.0, first.1);
        }
        let parts = (sweep.abs() / FRAC_PI_2).ceil().max(1.);
        let step = sweep / parts;
        let k = 4. / 3. * (step / 4.).tan();
        let mut a = from;
        let mut left = parts;
        while left > 0.5 {
            let b = a + step;
            let one = put(rx * (a.cos() - k * a.sin()), ry * (a.sin() + k * a.cos()));
            let two = put(rx * (b.cos() + k * b.sin()), ry * (b.sin() - k * b.cos()));
            let end = on(b);
            self.cubic_to([one.0, one.1, two.0, two.1, end.0, end.1]);
            a = b;
            left -= 1.;
        }
    }

    pub(crate) fn arc_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, r: f32) {
        let Some((x0, y0)) = self.at else {
            return self.move_to(x1, y1);
        };
        let (ax, ay) = (x0 - x1, y0 - y1);
        let (bx, by) = (x2 - x1, y2 - y1);
        let (la, lb) = (ax.hypot(ay), bx.hypot(by));
        let cross = ax * by - ay * bx;
        if r <= 0. || la < 1e-6 || lb < 1e-6 || cross.abs() < 1e-6 * la * lb {
            return self.line_to(x1, y1);
        }
        let half = ((ax * bx + ay * by) / (la * lb)).clamp(-1., 1.).acos() / 2.;
        let reach = r / half.tan();
        let one = (x1 + ax / la * reach, y1 + ay / la * reach);
        let two = (x1 + bx / lb * reach, y1 + by / lb * reach);
        let (mx, my) = (ax / la + bx / lb, ay / la + by / lb);
        let lm = mx.hypot(my);
        let far = r / half.sin();
        let center = (x1 + mx / lm * far, y1 + my / lm * far);
        let from = (one.1 - center.1).atan2(one.0 - center.0);
        let to = (two.1 - center.1).atan2(two.0 - center.0);
        self.ellipse(center, (r, r), 0., (from, to), cross > 0.);
    }

    pub(crate) fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.move_to(x, y);
        self.line_to(x + w, y);
        self.line_to(x + w, y + h);
        self.line_to(x, y + h);
        self.close();
    }

    /// Adds a path written as SVG text.
    pub(crate) fn text_path(&mut self, text: &str) {
        for part in svgtypes::SimplifyingPathParser::from(text) {
            use svgtypes::SimplePathSegment as P;
            #[expect(clippy::cast_possible_truncation, reason = "coordinates of a drawing")]
            let n = |v: f64| v as f32;
            match part {
                Ok(P::MoveTo { x, y }) => self.move_to(n(x), n(y)),
                Ok(P::LineTo { x, y }) => self.line_to(n(x), n(y)),
                Ok(P::CurveTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x,
                    y,
                }) => {
                    self.cubic_to([n(x1), n(y1), n(x2), n(y2), n(x), n(y)]);
                }
                Ok(P::Quadratic { x1, y1, x, y }) => self.quad_to(n(x1), n(y1), n(x), n(y)),
                Ok(P::ClosePath) => self.close(),
                Err(_) => return,
            }
        }
    }

    pub(crate) fn clip(&mut self, rule: FillRule) {
        self.state.clip = Some(Arc::new(Clip {
            around: self.state.clip.take(),
            path: self.path.clone().finish(),
            rule,
        }));
    }

    pub(crate) fn fill(&mut self, ink: &Ink, look: Look, rule: FillRule) {
        if let Some(path) = self.path.clone().finish() {
            self.draw(path, ink, look, rule);
        }
    }

    pub(crate) fn fill_rect(&mut self, r: [f32; 4], ink: &Ink, look: Look) {
        if let Some(path) = self.rect_path(r) {
            self.draw(path, ink, look, FillRule::Winding);
        }
    }

    fn rect_path(&self, [x, y, w, h]: [f32; 4]) -> Option<Path> {
        let mut path = PathBuilder::new();
        for (i, (x, y)) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
            .into_iter()
            .enumerate()
        {
            let (x, y) = self.to_pixels(x, y);
            if i == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        path.finish()
    }

    pub(crate) fn clear_rect(&mut self, r: [f32; 4]) {
        let whole = self.state.transform.is_identity()
            && self.state.clip.is_none()
            && r[0] <= 0.
            && r[1] <= 0.
            && r[0] + r[2] >= self.pixels.width() as f32 - 1.
            && r[1] + r[3] >= self.pixels.height() as f32 - 1.;
        if whole {
            self.steps.clear();
            return self.pixels.fill(Color::TRANSPARENT);
        }
        if let Some(path) = self.rect_path(r) {
            let rows = rows(&path, 1.);
            self.step(Op::Clear(path), rows);
        }
    }

    pub(crate) fn stroke(&mut self, ink: &Ink, look: Look, line: &Line) {
        let Some(back) = self.state.transform.invert() else {
            return;
        };
        if line.width <= 0. {
            return;
        }
        if let Some(path) = self.path.clone().finish().and_then(|p| p.transform(back)) {
            let mut stroke = Stroke {
                width: line.width,
                line_cap: line.cap,
                line_join: line.join,
                ..Stroke::default()
            };
            if !line.dash.is_empty() {
                let mut dash = line.dash.clone();
                if dash.len() % 2 == 1 {
                    dash.extend_from_slice(&line.dash);
                }
                stroke.dash = StrokeDash::new(dash, line.offset);
            }
            let own = self.state.transform;
            let scale = own.sx.hypot(own.ky).max(own.kx.hypot(own.sy));
            let dashed = stroke.dash.as_ref().and_then(|d| path.dash(d, scale));
            let outline = dashed
                .as_ref()
                .unwrap_or(&path)
                .stroke(&stroke, scale)
                .and_then(|p| p.transform(own));
            // Thinner than a pixel it has a way of its own.
            let least = (own.sx * own.sy - own.kx * own.ky).abs().sqrt();
            if stroke.width * least > 1.
                && let Some(outline) = outline
            {
                return self.draw(outline, ink, look, FillRule::Winding);
            }
            if let Some(outline) = &outline {
                self.shadow(outline, look, FillRule::Winding);
            }
            let Some(shader) = shader(ink, look.alpha, Transform::identity()) else {
                return;
            };
            let around = outline.as_ref().map_or((0., f32::MAX), |p| rows(p, 2.));
            self.step(Op::Hair(path, stroke, own, painted(shader, look)), around);
        }
    }

    /// Draws a figure in pixels, and its shadow under it.
    fn draw(&mut self, path: Path, ink: &Ink, look: Look, rule: FillRule) {
        self.shadow(&path, look, rule);
        if let Some(shader) = shader(ink, look.alpha, self.state.transform) {
            let rows = rows(&path, 1.);
            self.step(Op::Fill(path, rule, painted(shader, look)), rows);
        }
    }

    fn shadow(&mut self, path: &Path, look: Look, rule: FillRule) {
        let Some((blur, color)) = look.shadow.filter(|(blur, c)| *blur > 0. && c[3] > 0.) else {
            return;
        };
        let bounds = path.bounds();
        let room = blur * 1.5 + 2.;
        let (w, h) = (self.pixels.width() as f32, self.pixels.height() as f32);
        let left = (bounds.left() - room).floor().clamp(-room, w).floor();
        let top = (bounds.top() - room).floor().clamp(-room, h).floor();
        let right = (bounds.right() + room).ceil().clamp(0., w + room);
        let bottom = (bounds.bottom() + room).ceil().clamp(0., h + room);
        if right - left < 1. || bottom - top < 1. {
            return;
        }
        let shadow = Shadow {
            path: path.clone(),
            rule,
            sigma: blur / 2.,
            color: [color[0], color[1], color[2], color[3] * look.alpha],
            place: (left, top, right - left, bottom - top),
        };
        let op = Op::Shadow(shadow, look.blend, OnceLock::new());
        self.step(op, (top, bottom));
    }

    /// Draws another canvas in the box `r`; `glow`: with a shadow all around it, by blur and color.
    pub(crate) fn image(
        &mut self,
        from: &Pixmap,
        r: [f32; 4],
        smooth: bool,
        look: Look,
        glow: Option<(f32, [f32; 4])>,
    ) {
        let (w, h) = (from.width() as f32, from.height() as f32);
        let place = self
            .state
            .transform
            .pre_translate(r[0], r[1])
            .pre_scale(r[2] / w, r[3] / h);
        let paint = PixmapPaint {
            opacity: look.alpha,
            blend_mode: look.blend,
            quality: if smooth {
                FilterQuality::Bilinear
            } else {
                FilterQuality::Nearest
            },
        };
        self.pixels();
        let mut steps = Vec::new();
        let layer = glow.and_then(|(blur, color)| glowing(from, blur, color));
        let all = (0., f32::MAX);
        let clip = self.state.clip.clone();
        if let Some((layer, room)) = &layer {
            let place = place
                .pre_translate(-room, -room)
                .pre_scale(layer.times, layer.times);
            steps.push(Step {
                op: Op::Image(layer.pixels.as_ref(), place, soft(paint)),
                clip: clip.clone(),
                rows: all,
            });
        }
        steps.push(Step {
            op: Op::Image(from.as_ref(), place, paint),
            clip,
            rows: all,
        });
        self::paint(&mut self.pixels, &steps);
    }

    /// The pixels of a box, not premultiplied, as `getImageData` gives them.
    pub(crate) fn read(&mut self, x: i32, y: i32, w: u32, h: u32) -> Vec<u8> {
        IntRect::from_xywh(x, y, w, h)
            .and_then(|r| self.pixels().clone_rect(r))
            .map_or_else(Vec::new, Pixmap::take_demultiplied)
    }
}

/// The rows of the canvas a figure is in, and `room` more.
fn rows(path: &Path, room: f32) -> (f32, f32) {
    let bounds = path.bounds();
    (bounds.top() - room, bounds.bottom() + room)
}

fn painted(shader: Shader<'static>, look: Look) -> Paint<'static> {
    Paint {
        shader,
        blend_mode: look.blend,
        anti_alias: true,
        ..Paint::default()
    }
}

const fn soft(paint: PixmapPaint) -> PixmapPaint {
    PixmapPaint {
        quality: FilterQuality::Bilinear,
        ..paint
    }
}

/// How much smaller a blur by `sigma` can be made.
fn smaller(sigma: f32) -> f32 {
    (sigma / 2.4).floor().clamp(1., 4.)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a size within the canvas's"
)]
fn side(v: f32) -> u32 {
    v.ceil().clamp(1., 8192.) as u32
}

impl Shadow {
    fn made(&self) -> Option<Layer> {
        let (left, top, w, h) = self.place;
        let times = smaller(self.sigma);
        let mut shape = Mask::new(side(w / times), side(h / times))?;
        let own = Transform::from_translate(-left, -top).post_scale(1. / times, 1. / times);
        shape.fill_path(&self.path, self.rule, true, own);
        blurred(&mut shape, self.sigma / times);
        let pixels = tinted(&shape, self.color)?;
        Some(Layer { pixels, times })
    }
}

/// The glow around a drawing, and how far it reaches out of it.
fn glowing(from: &Pixmap, blur: f32, color: [f32; 4]) -> Option<(Layer, f32)> {
    let times = smaller(blur);
    let room = (blur * 3. / times).ceil() * times;
    let (w, h) = (from.width() as f32, from.height() as f32);
    let mut small = Pixmap::new(side((w + room * 2.) / times), side((h + room * 2.) / times))?;
    small.draw_pixmap(
        0,
        0,
        from.as_ref(),
        &soft(PixmapPaint::default()),
        Transform::from_translate(room, room).post_scale(1. / times, 1. / times),
        None,
    );
    let mut shape = Mask::from_pixmap(small.as_ref(), tiny_skia::MaskType::Alpha);
    blurred(&mut shape, blur / times);
    let pixels = tinted(&shape, color)?;
    Some((Layer { pixels, times }, room))
}

/// Paints `steps`, one over another.
fn paint(pixels: &mut Pixmap, steps: &[Step<'_>]) {
    /// Less than this a strip isn't worth its thread.
    const LEAST: u32 = 24;
    if steps.is_empty() {
        return;
    }
    let (w, h) = (pixels.width(), pixels.height());
    let many = (h / LEAST).clamp(1, 16);
    let pool = painters().filter(|_| many > 1 && w * h > 6400);
    let Some(pool) = pool else {
        return strip(&mut pixels.as_mut(), 0, steps);
    };
    let tall = h.div_ceil(many);
    let bytes = tall as usize * w as usize * 4;
    pool.in_place_scope(|scope| {
        for step in steps {
            if let Op::Shadow(shadow, _, layer) = &step.op {
                scope.spawn(move |_| {
                    layer.get_or_init(|| shadow.made());
                });
            }
        }
    });
    pool.in_place_scope(|scope| {
        let mut top = 0;
        for part in pixels.data_mut().chunks_mut(bytes) {
            let (first, high) = (top, tall.min(h - top));
            top += high;
            scope.spawn(move |_| {
                if let Some(mut part) = PixmapMut::from_bytes(part, w, high) {
                    strip(&mut part, first, steps);
                }
            });
        }
    });
}

type Clips = HashMap<*const Clip, Option<Mask>>;

/// Makes the clip for a strip, and those around it.
fn clipped(clip: &Arc<Clip>, clips: &mut Clips, (w, h): (u32, u32), up: Transform) {
    let key = Arc::as_ptr(clip);
    if clips.contains_key(&key) {
        return;
    }
    let around = clip.around.as_ref().and_then(|around| {
        clipped(around, clips, (w, h), up);
        clips.get(&Arc::as_ptr(around)).cloned().flatten()
    });
    let mask = match (&clip.path, around) {
        (Some(path), Some(mut mask)) => {
            mask.intersect_path(path, clip.rule, true, up);
            Some(mask)
        }
        (Some(path), None) => Mask::new(w, h).map(|mut mask| {
            mask.fill_path(path, clip.rule, true, up);
            mask
        }),
        (None, _) => Mask::new(w, h),
    };
    clips.insert(key, mask);
}

/// Paints what of `steps` is in one strip of the canvas, from its row `top` down.
fn strip(to: &mut PixmapMut<'_>, top: u32, steps: &[Step<'_>]) {
    let (from, size) = (top as f32, (to.width(), to.height()));
    let until = from + size.1 as f32;
    let up = Transform::from_translate(0., -from);
    let mut clips = Clips::new();
    for step in steps {
        if step.rows.1 <= from || step.rows.0 >= until {
            continue;
        }
        if let Some(clip) = &step.clip {
            clipped(clip, &mut clips, size, up);
        }
        let clip = step
            .clip
            .as_ref()
            .and_then(|clip| clips.get(&Arc::as_ptr(clip))?.as_ref());
        match &step.op {
            Op::Clear(path) => {
                let paint = Paint {
                    blend_mode: BlendMode::Clear,
                    ..Paint::default()
                };
                to.fill_path(path, &paint, FillRule::Winding, up, clip);
            }
            Op::Fill(path, rule, paint) => to.fill_path(path, paint, *rule, up, clip),
            Op::Hair(path, stroke, own, paint) => {
                to.stroke_path(path, paint, stroke, own.post_translate(0., -from), clip);
            }
            Op::Shadow(shadow, blend, layer) => {
                if let Some(layer) = layer.get_or_init(|| shadow.made()) {
                    let paint = PixmapPaint {
                        blend_mode: *blend,
                        ..PixmapPaint::default()
                    };
                    let (x, y, ..) = shadow.place;
                    let own = Transform::from_translate(x, y - from);
                    if layer.times > 1. {
                        let own = own.pre_scale(layer.times, layer.times);
                        to.draw_pixmap(0, 0, layer.pixels.as_ref(), &soft(paint), own, clip);
                    } else {
                        to.draw_pixmap(0, 0, layer.pixels.as_ref(), &paint, own, clip);
                    }
                }
            }
            Op::Image(image, own, paint) => {
                to.draw_pixmap(0, 0, *image, paint, own.post_translate(0., -from), clip);
            }
        }
    }
}

fn rgba([r, g, b, a]: [f32; 4]) -> Color {
    let c = |v: f32| if v.is_finite() { v.clamp(0., 1.) } else { 0. };
    Color::from_rgba(c(r), c(g), c(b), c(a)).unwrap_or(Color::TRANSPARENT)
}

fn shader(ink: &Ink, alpha: f32, transform: Transform) -> Option<Shader<'static>> {
    match ink {
        Ink::Color([r, g, b, a]) => Some(Shader::SolidColor(rgba([*r, *g, *b, a * alpha]))),
        Ink::Gradient(kind, n, stops) => {
            let mut stops: Vec<_> = stops
                .iter()
                .map(|(at, [r, g, b, a])| {
                    GradientStop::new(at.clamp(0., 1.), rgba([*r, *g, *b, a * alpha]))
                })
                .collect();
            if stops.is_empty() {
                return None;
            }
            if let [only] = stops.as_slice() {
                stops.push(*only);
            }
            let n = |i: usize| n.get(i).copied().unwrap_or(0.);
            let pad = SpreadMode::Pad;
            match kind {
                0 => LinearGradient::new(
                    Point::from_xy(n(0), n(1)),
                    Point::from_xy(n(2), n(3)),
                    stops,
                    pad,
                    transform,
                ),
                1 => RadialGradient::new(
                    Point::from_xy(n(0), n(1)),
                    n(2),
                    Point::from_xy(n(3), n(4)),
                    n(5),
                    stops,
                    pad,
                    transform,
                ),
                _ => {
                    let turn = Transform::from_rotate_at(n(0).to_degrees(), n(1), n(2));
                    SweepGradient::new(
                        Point::from_xy(n(1), n(2)),
                        0.,
                        360.,
                        stops,
                        pad,
                        transform.pre_concat(turn),
                    )
                }
            }
        }
    }
}

/// A color where `shape` is.
fn tinted(shape: &Mask, color: [f32; 4]) -> Option<Pixmap> {
    let mut layer = Pixmap::new(shape.width(), shape.height())?;
    let tint = rgba(color).premultiply().to_color_u8();
    let by = |c: u8, a: u8| u8::try_from(u16::from(c) * u16::from(a) / 255).unwrap_or(u8::MAX);
    let shades: Vec<_> = (0..=u8::MAX)
        .map(|a| {
            tiny_skia::PremultipliedColorU8::from_rgba(
                by(tint.red(), a),
                by(tint.green(), a),
                by(tint.blue(), a),
                by(tint.alpha(), a),
            )
        })
        .collect();
    for (p, a) in layer.pixels_mut().iter_mut().zip(shape.data()) {
        if let Some(shade) = shades[usize::from(*a)] {
            *p = shade;
        }
    }
    Some(layer)
}

/// Blurs by `sigma`, near enough to a Gaussian: three box blurs each way.
fn blurred(shape: &mut Mask, sigma: f32) {
    if sigma < 0.3 {
        return;
    }
    let (w, h) = (shape.width() as usize, shape.height() as usize);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few pixels"
    )]
    let radius = (((sigma * sigma * 4. + 1.).sqrt() - 1.) / 2.)
        .round()
        .max(1.) as usize;
    let mut other = vec![0_u8; w * h];
    let data = shape.data_mut();
    for _ in 0..3 {
        box_blur(data, &mut other, w, h, radius);
        box_blur(&other, data, h, w, radius);
    }
}

/// Blurs each row of `from`, writing it as a column of `to`.
fn box_blur(from: &[u8], to: &mut [u8], w: usize, h: usize, radius: usize) {
    // Division by a multiplication: the sums stay under 2^24.
    let wide = u32::try_from(radius * 2 + 1).unwrap_or(1);
    let by = (1_u64 << 32) / u64::from(wide) + 1;
    for (y, row) in from.chunks_exact(w).enumerate() {
        let mut sum: u32 = row.iter().take(radius + 1).map(|c| u32::from(*c)).sum();
        for x in 0..w {
            to[x * h + y] = u8::try_from((u64::from(sum) * by) >> 32).unwrap_or(u8::MAX);
            if let Some(c) = row.get(x + radius + 1) {
                sum += u32::from(*c);
            }
            if x >= radius {
                sum -= u32::from(row[x - radius]);
            }
        }
    }
}

/// A CSS color; what isn't one is black, as a canvas leaves the color it had.
pub(crate) fn color(text: &str) -> [f32; 4] {
    if let Ok(c) = text.trim().parse::<svgtypes::Color>() {
        let n = |v: u8| f32::from(v) / 255.;
        return [n(c.red), n(c.green), n(c.blue), n(c.alpha)];
    }
    [0., 0., 0., if text == "transparent" { 0. } else { 1. }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(all_at_once: bool) -> Vec<u8> {
        let mut c = Canvas::new(200, 200);
        let look = Look {
            alpha: 0.9,
            blend: BlendMode::SourceOver,
            shadow: Some((14., [0.9, 0.2, 0.1, 0.8])),
        };
        let ink = Ink::Gradient(
            0,
            vec![0., 0., 90., 140.],
            vec![(0., [1., 0., 0., 1.]), (1., [0., 0.4, 1., 1.])],
        );
        let line = Line {
            width: 5.,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: Vec::new(),
            offset: 0.,
        };
        c.multiply(Transform::from_row(1.1, 0.1, -0.1, 1.1, 12., 6.));
        c.save();
        c.begin();
        c.ellipse((80., 80.), (70., 60.), 0.3, (0., 7.), false);
        c.clip(FillRule::Winding);
        c.fill(&ink, look, FillRule::Winding);
        c.rect(30., 40., 80., 90.);
        c.stroke(&ink, look, &line);
        c.stroke(&ink, look, &Line { width: 0.4, ..line });
        c.clear_rect([60., 60., 20., 50.]);
        c.restore();
        c.fill_rect([120., 100., 30., 60.], &ink, look);
        if all_at_once {
            let steps = std::mem::take(&mut c.steps);
            strip(&mut c.pixels.as_mut(), 0, &steps);
        }
        c.pixels().data().to_vec()
    }

    /// Where one strip ends and the next one begins nothing shows.
    #[test]
    fn strips_paint_what_one_piece_does() {
        let (strips, whole) = (drawn(false), drawn(true));
        assert!(whole.iter().any(|v| *v > 0), "something is drawn");
        // The edge of a curve is cut a little differently where it leaves a strip.
        let off = strips
            .iter()
            .zip(&whole)
            .filter(|(a, b)| a.abs_diff(**b) > 3);
        let off = off.count();
        assert!(off * 100 < whole.len(), "{off} of {}", whole.len());
    }

    /// A gradient is where it is for a fill also for a stroke, whatever the transform.
    #[test]
    fn a_stroke_has_its_gradient_in_place() {
        let mut c = Canvas::new(100, 20);
        c.multiply(Transform::from_scale(2., 2.));
        let ink = Ink::Gradient(
            0,
            vec![0., 0., 50., 0.],
            vec![(0., [0., 0., 0., 1.]), (1., [1., 1., 1., 1.])],
        );
        let look = Look {
            alpha: 1.,
            blend: BlendMode::SourceOver,
            shadow: None,
        };
        let line = Line {
            width: 6.,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            dash: Vec::new(),
            offset: 0.,
        };
        c.begin();
        c.move_to(0., 5.);
        c.line_to(50., 5.);
        c.stroke(&ink, look, &line);
        let middle = c
            .pixels()
            .pixel(50, 10)
            .map_or(0, tiny_skia::PremultipliedColorU8::red);
        assert!((118..=138).contains(&middle), "{middle}");
    }
}
