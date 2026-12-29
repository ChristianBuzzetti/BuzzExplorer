// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Boberto, the mascot of the Buzz apps, alive: `BuzzAgent`'s own engine
//! (`assets/boberto.js`, as it is there) run by `QuickJS` in a page of a few elements
//! (`page.js`), and its canvas drawn here (`canvas.rs`). No browser, and nothing of the system:
//! the engine can draw, tell the time and keep its choices, which the app stores.
//!
//! [`Boberto`] is one engine; it isn't `Send`, and the app gives it a thread.

mod canvas;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use rquickjs::{CatchResultExt as _, Context, Ctx, Function, Object, Runtime};
use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, Pixmap, Transform};

use canvas::{Canvas, Ink, Line, Look, color};

/// What the engine keeps (`localStorage`): the user's choices, by its own names.
pub type Choices = BTreeMap<String, String>;

/// The box he is drawn in, in units of his drawing: his canvas (20 by 21) with room for his
/// jumps and what flies out of him. [`FEET`] is where he stands in it.
pub const BOX: (f32, f32) = (30., 29.9);
/// The left and top of his canvas in [`BOX`].
pub const CANVAS_AT: (f32, f32) = (5., 5.5);
/// The height his feet are at in [`BOX`].
pub const FEET: f32 = 25.5;

/// A picture, four bytes a pixel (red, green, blue, opacity), not premultiplied.
#[derive(Clone, Debug, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is what its name says")]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Picture {
    fn of(pixels: &Pixmap) -> Self {
        Self {
            width: pixels.width(),
            height: pixels.height(),
            pixels: pixels.clone().take_demultiplied(),
        }
    }
}

/// Something he can wear or do.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Item {
    /// The engine's name for it.
    pub id: String,
    /// What people call it, in Spanish.
    pub name: String,
    /// An emoji, or nothing.
    pub icon: String,
    /// `#rrggbb`, or nothing.
    pub color: String,
    /// Which part of its list it is in, or nothing.
    pub group: String,
    /// A line about it, or nothing.
    pub help: String,
}

/// Everything he can wear and do.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[expect(missing_docs, reason = "each is what its name says")]
pub struct Catalog {
    pub gestures: Vec<Item>,
    pub hats: Vec<Item>,
    pub hat_colors: Vec<Item>,
    pub hat_details: Vec<Item>,
    pub skins: Vec<Item>,
    pub eyes: Vec<Item>,
    pub materials: Vec<Item>,
    pub visors: Vec<Item>,
    pub glows: Vec<Item>,
    pub body_effects: Vec<Item>,
    pub hat_effects: Vec<Item>,
    pub backs: Vec<Item>,
    pub borders: Vec<Item>,
    pub cursor: Vec<Item>,
    pub click: Vec<Item>,
}

/// What is chosen, by the ids of [`Catalog`]; a color of the user's own is `#rrggbb`.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[expect(missing_docs, reason = "each is what its name says")]
pub struct State {
    pub material: String,
    pub hat: String,
    pub skin: String,
    pub skin_color: String,
    pub eyes: String,
    pub hat_color: String,
    pub hat_detail: String,
    pub visor: String,
    pub visor_color: String,
    pub glow: String,
    pub body_effects: Vec<String>,
    pub hat_effects: Vec<String>,
    pub back: String,
    pub back_opacity: f32,
    pub border: String,
    pub cursor: String,
    pub click: String,
    /// What he wears in a few words, and only his accessory.
    pub look: String,
    pub hat_name: String,
}

/// What a tick leaves.
#[derive(Debug, Default)]
pub struct Tick {
    /// How he looks now, if that changed; `Some(None)`: he isn't shown.
    pub picture: Option<Option<Picture>>,
    /// When there is something to do again, in milliseconds.
    pub next: Option<f64>,
    /// His choices changed ([`Boberto::choices`]).
    pub chose: bool,
}

#[derive(Default)]
struct Native {
    canvases: HashMap<u32, Canvas>,
    last: u32,
    shown: Option<u32>,
    choices: Choices,
    chose: bool,
    log: Vec<String>,
}

type Shared = Rc<RefCell<Native>>;

/// The engine could not start or a call into it failed: what it said.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// The engine, running.
pub struct Boberto {
    // Before the runtime: it is dropped first.
    context: Context,
    runtime: Runtime,
    native: Shared,
}

impl Boberto {
    /// The engine with the user's `choices`, `unit` pixels for one of his drawing's units on a
    /// screen of `scale` device pixels each.
    ///
    /// # Errors
    ///
    /// The engine's own error, if it can't start.
    pub fn new(choices: Choices, unit: f32, scale: f32) -> Result<Self, Error> {
        let native: Shared = Rc::new(RefCell::new(Native {
            choices,
            ..Native::default()
        }));
        let oops = |e: rquickjs::Error| Error(e.to_string());
        let runtime = Runtime::new().map_err(oops)?;
        // Plenty for him, and an end to a loop that isn't one.
        runtime.set_memory_limit(256 << 20);
        runtime.set_max_stack_size(1 << 20);
        let context = Context::full(&runtime).map_err(oops)?;
        let this = Self {
            context,
            runtime,
            native,
        };
        this.with(|ctx| {
            let dollar = Object::new(ctx.clone())?;
            bind(&ctx, &dollar, &this.native)?;
            ctx.globals().set("$", dollar)?;
            ctx.eval::<(), _>(include_str!("page.js"))?;
            ctx.eval::<(), _>(format!("PAGE.start({unit},{scale})"))?;
            ctx.eval::<(), _>(include_str!("../assets/boberto.js"))?;
            ctx.eval::<(), _>(concat!(include_str!("scene.js"), "(PAGE, PAGE.theme_)"))?;
            ctx.eval::<(), _>("PAGE.ready()")
        })?;
        this.settle();
        Ok(this)
    }

    fn with<R>(&self, f: impl FnOnce(Ctx<'_>) -> rquickjs::Result<R>) -> Result<R, Error> {
        self.context
            .with(|ctx| f(ctx.clone()).catch(&ctx).map_err(|e| Error(e.to_string())))
    }

    /// Runs what promises left to do.
    fn settle(&self) {
        while matches!(self.runtime.execute_pending_job(), Ok(true)) {}
    }

    fn run(&self, code: &str) -> Result<(), Error> {
        let done = self.with(|ctx| ctx.eval::<(), _>(code));
        self.settle();
        done
    }

    /// Lives up to `now`, milliseconds from any start.
    ///
    /// # Errors
    ///
    /// The engine's own.
    pub fn tick(&self, now: f64) -> Result<Tick, Error> {
        self.run(&format!("PAGE.tick({now})"))?;
        let next = self.with(|ctx| ctx.eval::<f64, _>("PAGE.draw()"))?;
        let mut native = self.native.borrow_mut();
        let picture = native.shown.take().map(|id| {
            native
                .canvases
                .get_mut(&id)
                .map(|c| Picture::of(c.pixels()))
        });
        Ok(Tick {
            picture,
            next: (next >= 0.).then_some(next),
            chose: std::mem::take(&mut native.chose),
        })
    }

    /// Calls one of the engine's own methods (`window.BOBERTO`) with a list of values.
    ///
    /// # Errors
    ///
    /// The engine's own, or a method it doesn't have.
    pub fn call(&self, method: &str, args: &serde_json::Value) -> Result<serde_json::Value, Error> {
        self.page("call", &serde_json::json!([method, args]))
    }

    fn page(&self, method: &str, args: &serde_json::Value) -> Result<serde_json::Value, Error> {
        let code = format!("JSON.stringify(PAGE.{method}(...{args}) ?? null)");
        let text = self.with(|ctx| ctx.eval::<String, _>(code));
        self.settle();
        serde_json::from_str(&text?).map_err(|e| Error(e.to_string()))
    }

    /// The pointer is at a point of his canvas, in pixels at 100%.
    pub fn pointer(&self, x: f32, y: f32) {
        self.quiet(&format!("PAGE.pointer({x},{y})"));
    }

    /// The pointer went away.
    pub fn leave(&self) {
        self.quiet("PAGE.leave()");
    }

    /// A click at a point of his canvas.
    pub fn click(&self, x: f32, y: f32) {
        self.quiet(&format!("PAGE.click({x},{y})"));
    }

    /// Nobody sees him: he stops until someone does.
    pub fn set_hidden(&self, hidden: bool) {
        self.quiet(&format!("PAGE.hidden({hidden})"));
    }

    /// The system's animations are off.
    pub fn set_still(&self, still: bool) {
        self.quiet(&format!("PAGE.still({still})"));
    }

    /// On the stage of the Studio at a size of its own, or back in the sidebar.
    pub fn set_stage(&self, unit: Option<f32>) {
        self.quiet(&format!("PAGE.stage({})", unit.unwrap_or(0.)));
    }

    /// The size he has in the sidebar, and the screen's scale.
    pub fn set_size(&self, unit: f32, scale: f32) {
        self.quiet(&format!("PAGE.unit({unit},{scale})"));
    }

    /// The app's colors, by their CSS names (`--accent`, `--text`, ...).
    pub fn set_theme(&self, colors: &BTreeMap<&str, String>) {
        let _ = self.page("theme", &serde_json::json!([colors]));
    }

    /// Shows what he does with the pointer (`"cursor"`) or a click (`"clic"`).
    pub fn try_out(&self, what: &str) {
        let _ = self.page("try_", &serde_json::json!([what]));
    }

    /// What he is doing or wearing, in his own words (Spanish).
    pub fn doing(&self) -> String {
        self.page("gesture", &serde_json::json!([]))
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// A still picture of him in other clothes: `hat`, `character`, `visor`, as
    /// `renderPose` takes them.
    pub fn picture(&self, unit: f32, wearing: &serde_json::Value) -> Option<Picture> {
        self.drawn("picture", &serde_json::json!([unit, wearing]))
    }

    /// One of the scenes behind him, `width` by `height` at 100% on a screen of `scale`.
    pub fn back(&self, id: &str, (width, height): (f32, f32), scale: f32) -> Option<Picture> {
        self.drawn("back", &serde_json::json!([id, width, height, scale]))
    }

    /// One of the borders around the scene, with corners of `radius`.
    pub fn border(
        &self,
        id: &str,
        (width, height): (f32, f32),
        scale: f32,
        radius: f32,
    ) -> Option<Picture> {
        self.drawn(
            "border",
            &serde_json::json!([id, width, height, scale, radius]),
        )
    }

    /// Everything he can wear and do; and what he wears now.
    ///
    /// # Errors
    ///
    /// The engine's own.
    pub fn catalog(&self) -> Result<Catalog, Error> {
        let list = self.page("catalog", &serde_json::json!([]))?;
        serde_json::from_value(list).map_err(|e| Error(e.to_string()))
    }

    /// What is chosen now.
    ///
    /// # Errors
    ///
    /// The engine's own.
    pub fn state(&self) -> Result<State, Error> {
        let state = self.page("state", &serde_json::json!([]))?;
        serde_json::from_value(state).map_err(|e| Error(e.to_string()))
    }

    /// A drawing of `page.js`'s, whose canvas is taken from it.
    fn drawn(&self, method: &str, args: &serde_json::Value) -> Option<Picture> {
        let id = u32::try_from(self.page(method, args).ok()?.as_u64()?).ok()?;
        let mut canvas = self.native.borrow_mut().canvases.remove(&id)?;
        Some(Picture::of(canvas.pixels()))
    }

    /// What the engine keeps.
    pub fn choices(&self) -> Choices {
        self.native.borrow().choices.clone()
    }

    /// What went wrong inside the engine since the last time this was asked.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.native.borrow_mut().log)
    }

    fn quiet(&self, code: &str) {
        if let Err(e) = self.run(code) {
            self.native.borrow_mut().log.push(e.0);
        }
    }
}

fn blend(name: &str) -> BlendMode {
    match name {
        "lighter" => BlendMode::Plus,
        "source-atop" => BlendMode::SourceAtop,
        "source-in" => BlendMode::SourceIn,
        "destination-in" => BlendMode::DestinationIn,
        "destination-out" => BlendMode::DestinationOut,
        "destination-over" => BlendMode::DestinationOver,
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "overlay" => BlendMode::Overlay,
        _ => BlendMode::SourceOver,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "a list of functions, each on its own"
)]
fn bind<'js>(ctx: &Ctx<'js>, to: &Object<'js>, native: &Shared) -> rquickjs::Result<()> {
    /// A function on one canvas, with numbers.
    macro_rules! on {
        ($name:literal, |$c:ident $(, $n:ident)*| $body:expr) => {{
            let native = Rc::clone(native);
            to.set($name, Function::new(ctx.clone(), move |id: u32 $(, $n: f32)*| {
                if let Some($c) = native.borrow_mut().canvases.get_mut(&id) {
                    $body
                }
            })?)?;
        }};
    }
    on!("save", |c| c.save());
    on!("restore", |c| c.restore());
    on!("begin", |c| c.begin());
    on!("close", |c| c.close());
    on!("move", |c, x, y| c.move_to(x, y));
    on!("line", |c, x, y| c.line_to(x, y));
    on!("quad", |c, a, b, x, y| c.quad_to(a, b, x, y));
    on!("rect", |c, x, y, w, h| c.rect(x, y, w, h));
    on!("clear", |c, x, y, w, h| c.clear_rect([x, y, w, h]));
    on!("arcTo", |c, a, b, x, y, r| c.arc_to(a, b, x, y, r));
    on!("cubic", |c, a, b, d, e, x, y| c
        .cubic_to([a, b, d, e, x, y]));
    on!("multiply", |c, a, b, d, e, x, y| c
        .multiply(Transform::from_row(a, b, d, e, x, y)));
    on!("setTransform", |c, a, b, d, e, x, y| c
        .set_transform(Transform::from_row(a, b, d, e, x, y)));

    let n = Rc::clone(native);
    let make = move |w: u32, h: u32| {
        let mut n = n.borrow_mut();
        n.last += 1;
        let id = n.last;
        n.canvases.insert(id, Canvas::new(w, h));
        id
    };
    to.set("make", Function::new(ctx.clone(), make)?)?;
    let n = Rc::clone(native);
    let drop = move |id: u32| {
        n.borrow_mut().canvases.remove(&id);
    };
    to.set("drop", Function::new(ctx.clone(), drop)?)?;
    let n = Rc::clone(native);
    let get = move |id: u32| -> Vec<f32> {
        n.borrow().canvases.get(&id).map_or_else(Vec::new, |c| {
            let t = c.transform();
            vec![t.sx, t.ky, t.kx, t.sy, t.tx, t.ty]
        })
    };
    to.set("getTransform", Function::new(ctx.clone(), get)?)?;
    let n = Rc::clone(native);
    let ellipse = move |id: u32, v: Vec<f32>, back: bool| {
        if let (Some(c), [x, y, rx, ry, turn, from, to]) =
            (n.borrow_mut().canvases.get_mut(&id), v.as_slice())
        {
            c.ellipse((*x, *y), (*rx, *ry), *turn, (*from, *to), back);
        }
    };
    to.set("ellipse", Function::new(ctx.clone(), ellipse)?)?;
    let n = Rc::clone(native);
    let text = move |id: u32, d: String| {
        if let Some(c) = n.borrow_mut().canvases.get_mut(&id) {
            c.text_path(&d);
        }
    };
    to.set("text", Function::new(ctx.clone(), text)?)?;
    let n = Rc::clone(native);
    let clip = move |id: u32, even: bool| {
        if let Some(c) = n.borrow_mut().canvases.get_mut(&id) {
            c.clip(if even {
                FillRule::EvenOdd
            } else {
                FillRule::Winding
            });
        }
    };
    to.set("clip", Function::new(ctx.clone(), clip)?)?;
    let n = Rc::clone(native);
    let paint = move |id: u32,
                      what: String,
                      numbers: Vec<f32>,
                      gradient: Vec<f32>,
                      stops: Vec<f32>,
                      names: Vec<String>,
                      dash: Vec<f32>| {
        if let Some(c) = n.borrow_mut().canvases.get_mut(&id) {
            draw(c, &what, &numbers, &gradient, &stops, &names, dash);
        }
    };
    to.set("draw", Function::new(ctx.clone(), paint)?)?;
    let n = Rc::clone(native);
    let image = move |id: u32, from: u32, v: Vec<f32>, smooth: bool, how: String, glow: String| {
        let mut n = n.borrow_mut();
        let [x, y, w, h, alpha, blur] = v[..] else {
            return;
        };
        // Out while it is drawn: a canvas can be drawn on itself only through another.
        let Some(mut source) = n.canvases.remove(&from) else {
            return;
        };
        if let Some(c) = n.canvases.get_mut(&id) {
            let look = Look {
                alpha,
                blend: blend(&how),
                shadow: None,
            };
            let glow = (blur > 0.).then(|| (blur, color(&glow)));
            c.image(source.pixels(), [x, y, w, h], smooth, look, glow);
        }
        n.canvases.insert(from, source);
    };
    to.set("image", Function::new(ctx.clone(), image)?)?;
    let n = Rc::clone(native);
    let svg = move |id: u32, text: String| {
        if let Some(c) = n.borrow_mut().canvases.get_mut(&id) {
            draw_svg(c, &text);
        }
    };
    to.set("svg", Function::new(ctx.clone(), svg)?)?;
    let n = Rc::clone(native);
    let read = move |id: u32, x: i32, y: i32, w: u32, h: u32| -> Vec<u8> {
        n.borrow_mut()
            .canvases
            .get_mut(&id)
            .map_or_else(Vec::new, |c| c.read(x, y, w, h))
    };
    to.set("read", Function::new(ctx.clone(), read)?)?;
    let n = Rc::clone(native);
    let show = move |id: u32| n.borrow_mut().shown = Some(id);
    to.set("show", Function::new(ctx.clone(), show)?)?;
    let n = Rc::clone(native);
    let log = move |text: String| n.borrow_mut().log.push(text);
    to.set("log", Function::new(ctx.clone(), log)?)?;
    let n = Rc::clone(native);
    let keep = move |key: String, value: Option<String>| {
        let mut n = n.borrow_mut();
        match value {
            Some(value) => n.choices.insert(key, value),
            None => n.choices.remove(&key),
        };
        n.chose = true;
    };
    to.set("keep", Function::new(ctx.clone(), keep)?)?;
    let n = Rc::clone(native);
    let stored = move || {
        let list: Vec<_> = n.borrow().choices.clone().into_iter().collect();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
    };
    to.set("stored", Function::new(ctx.clone(), stored)?)?;
    Ok(())
}

/// Draws an SVG of the canvas's size over it.
fn draw_svg(canvas: &mut Canvas, text: &str) {
    use resvg::{tiny_skia as skia, usvg};
    let (w, h) = canvas.size();
    let Ok(tree) = usvg::Tree::from_str(text, &usvg::Options::default()) else {
        return;
    };
    let Some(mut layer) = skia::Pixmap::new(w, h) else {
        return;
    };
    resvg::render(&tree, skia::Transform::identity(), &mut layer.as_mut());
    // Not the same tiny-skia as the canvas's, but the same pixels.
    if let Some(layer) = tiny_skia::PixmapRef::from_bytes(layer.data(), w, h) {
        let paint = tiny_skia::PixmapPaint::default();
        canvas
            .pixels()
            .draw_pixmap(0, 0, layer, &paint, Transform::identity(), None);
    }
}

/// A fill or a stroke, as `page.js` sends it (`Context._draw`).
fn draw(
    canvas: &mut Canvas,
    what: &str,
    numbers: &[f32],
    gradient: &[f32],
    stops: &[f32],
    names: &[String],
    dash: Vec<f32>,
) {
    let n = |i: usize| numbers.get(i).copied().unwrap_or(0.);
    let name = |i: usize| names.get(i).map_or("", String::as_str);
    let colors = names.get(4..).unwrap_or_default();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0 to 2, checked"
    )]
    let ink = if n(0) < 0. {
        Ink::Color(color(name(4)))
    } else {
        let stops = stops.iter().zip(colors).map(|(at, c)| (*at, color(c)));
        Ink::Gradient(n(0) as u8, gradient.to_vec(), stops.collect())
    };
    let look = Look {
        alpha: n(1),
        blend: blend(name(0)),
        shadow: (n(2) > 0.).then(|| (n(2), color(name(1)))),
    };
    match what {
        "stroke" => {
            let line = Line {
                width: n(3),
                cap: match name(2) {
                    "round" => LineCap::Round,
                    "square" => LineCap::Square,
                    _ => LineCap::Butt,
                },
                join: match name(3) {
                    "round" => LineJoin::Round,
                    "bevel" => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                },
                dash,
                offset: n(4),
            };
            canvas.stroke(&ink, look, &line);
        }
        "rect" => canvas.fill_rect([n(5), n(6), n(7), n(8)], &ink, look),
        "evenodd" => canvas.fill(&ink, look, FillRule::EvenOdd),
        _ => canvas.fill(&ink, look, FillRule::Winding),
    }
}
