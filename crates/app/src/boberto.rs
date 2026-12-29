// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Boberto in the app: his engine (`arke_boberto`) on a thread of its own, one for all the
//! windows, and what the views draw of him ([`Boberto`]).
//!
//! The thread is asked with [`Ask`] and answers with [`News`]. It sleeps until the engine has
//! something to do, and he is stopped while nobody sees him: no window in front, or no view that
//! draws his pictures. The engine keeps the user's choices, which the settings store.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use arke_boberto::{Boberto as Engine, Catalog, Choices, Picture, State};
use gpui::{App, AppContext as _, Context, Entity, Global, RenderImage, Rgba, Subscription};
use serde_json::{Value, json};

use crate::settings::SettingsStore;
use crate::theme;

/// The least between two of his frames.
const FRAME: Duration = Duration::from_millis(16);
/// From one of his frames to the next on the Studio's stage, and the least between them.
const STAGE_FRAME: Duration = Duration::from_millis(28);
const BREATH: Duration = Duration::from_millis(2);
/// The same in the sidebar, where he is small and there all day.
const SMALL_FRAME: Duration = Duration::from_millis(33);
/// Pictures nobody drew before he is stopped.
const UNSEEN: u32 = 40;
/// The most pixels of the screen one unit of his drawing has: past it a frame takes too long.
pub(crate) const SHARPEST: f32 = 18.;

/// A drawing of the engine's that isn't him alive, by what it is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Art {
    /// Him made of a material, or of none.
    Material(String),
    /// Him with a visor.
    Visor(String),
    /// A scene behind him, of a width and height.
    Back(String, u16, u16),
    /// A border around it.
    Border(String, u16, u16),
}

enum Ask {
    Pointer(f32, f32),
    Leave,
    Click(f32, f32),
    Hidden(bool),
    Still(bool),
    Stage(Option<f32>),
    Size(f32, f32),
    Theme(BTreeMap<&'static str, String>),
    Call(&'static str, Value),
    Try(&'static str),
    /// The engine again, with these choices.
    Restart(Choices),
    Art(Art, f32),
}

enum News {
    Picture(Option<Arc<RenderImage>>),
    Catalog(Box<Catalog>),
    State(Box<State>),
    Choices(Choices),
    Doing(String),
    Art(Art, Option<Arc<RenderImage>>),
}

/// His picture as the window draws it.
fn image(picture: Picture) -> Option<Arc<RenderImage>> {
    let mut bgra = picture.pixels;
    for p in bgra.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(picture.width, picture.height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

fn draw(engine: &Engine, art: &Art, scale: f32) -> Option<Picture> {
    let small = 4. * scale;
    match art {
        Art::Material(id) => {
            let id = (!id.is_empty()).then_some(id);
            engine.picture(small, &json!({ "hat": "limpio", "character": id }))
        }
        Art::Visor(id) => {
            let wearing = json!({ "hat": "limpio", "character": null, "visor": id });
            engine.picture(small, &wearing)
        }
        Art::Back(id, w, h) => engine.back(id, (f32::from(*w), f32::from(*h)), scale),
        Art::Border(id, w, h) => engine.border(id, (f32::from(*w), f32::from(*h)), scale, RADIUS),
    }
}

/// The corners of the scene around him.
pub(crate) const RADIUS: f32 = 12.;

/// The engine's thread: until nobody can ask it any more.
struct Host {
    engine: Engine,
    size: (f32, f32),
    colors: BTreeMap<&'static str, String>,
    still: bool,
    stage: Option<f32>,
    doing: String,
    news: flume::Sender<News>,
}

impl Host {
    fn new(choices: Choices, news: flume::Sender<News>) -> Result<Self, arke_boberto::Error> {
        let size = (5., 1.);
        Ok(Self {
            engine: Engine::new(choices, size.0, size.1)?,
            size,
            colors: BTreeMap::new(),
            still: false,
            stage: None,
            doing: String::new(),
            news,
        })
    }

    fn tell_state(&self) {
        match self.engine.state() {
            Ok(state) => {
                let _ = self.news.send(News::State(Box::new(state)));
            }
            Err(e) => log::warn!("Boberto: {e}"),
        }
    }

    fn answer(&mut self, ask: Ask) {
        let engine = &self.engine;
        match ask {
            Ask::Pointer(x, y) => engine.pointer(x, y),
            Ask::Leave => engine.leave(),
            Ask::Click(x, y) => engine.click(x, y),
            Ask::Hidden(hidden) => engine.set_hidden(hidden),
            Ask::Still(still) => {
                self.still = still;
                engine.set_still(still);
            }
            Ask::Stage(unit) => {
                self.stage = unit;
                engine.set_stage(unit);
            }
            Ask::Size(unit, scale) => {
                self.size = (unit, scale);
                engine.set_size(unit, scale);
            }
            Ask::Theme(colors) => {
                engine.set_theme(&colors);
                self.colors = colors;
            }
            Ask::Call(method, args) => {
                if let Err(e) = engine.call(method, &args) {
                    log::warn!("Boberto: {method}: {e}");
                }
                self.tell_state();
            }
            Ask::Try(what) => engine.try_out(what),
            Ask::Restart(choices) => match Engine::new(choices, self.size.0, self.size.1) {
                Ok(engine) => {
                    engine.set_theme(&self.colors);
                    engine.set_still(self.still);
                    engine.set_stage(self.stage);
                    self.engine = engine;
                    self.tell_state();
                    let _ = self.news.send(News::Choices(self.engine.choices()));
                }
                Err(e) => log::warn!("Boberto: {e}"),
            },
            Ask::Art(art, scale) => {
                let drawn = draw(engine, &art, scale).and_then(image);
                let _ = self.news.send(News::Art(art, drawn));
            }
        }
    }

    /// One turn of the engine: how long until the next one, if nothing is asked before.
    fn turn(&mut self, now: f64) -> Option<Duration> {
        if let Some(wait) = crate::calm::wait() {
            return Some(wait);
        }
        let began = Instant::now();
        let tick = match self.engine.tick(now) {
            Ok(tick) => tick,
            Err(e) => {
                log::warn!("Boberto: {e}");
                return None;
            }
        };
        for line in self.engine.take_log() {
            log::warn!("Boberto: {line}");
        }
        if let Some(picture) = tick.picture {
            let _ = self.news.send(News::Picture(picture.and_then(image)));
        }
        if tick.chose {
            let _ = self.news.send(News::Choices(self.engine.choices()));
            self.tell_state();
        }
        let doing = self.engine.doing();
        if doing != self.doing {
            self.doing.clone_from(&doing);
            let _ = self.news.send(News::Doing(doing));
        }
        let took = began.elapsed();
        let rest = if self.stage.is_some() {
            // Looked at: as smooth as he can be, up to `STAGE_FRAME` from one to the next.
            STAGE_FRAME.saturating_sub(took).max(BREATH)
        } else {
            // A frame that took long leaves the processor alone for longer.
            SMALL_FRAME.max(took.mul_f64(1.5))
        };
        tick.next
            .map(|ms| Duration::from_secs_f64(ms.min(3_600_000.) / 1000.).max(rest))
    }

    fn run(mut self, asks: &flume::Receiver<Ask>) {
        match self.engine.catalog() {
            Ok(catalog) => {
                let _ = self.news.send(News::Catalog(Box::new(catalog)));
            }
            Err(e) => log::warn!("Boberto: {e}"),
        }
        self.tell_state();
        let start = Instant::now();
        let mut next = Some(Duration::ZERO);
        let mut last = Instant::now();
        loop {
            let first = match next {
                Some(wait) => match asks.recv_timeout(wait) {
                    Ok(ask) => Some(ask),
                    Err(_) if asks.is_disconnected() => return,
                    Err(_) => None,
                },
                None => match asks.recv() {
                    Ok(ask) => Some(ask),
                    Err(_) => return,
                },
            };
            // The pointer moves more often than he is drawn: its last place is the one that counts.
            if first.is_some() {
                std::thread::sleep(FRAME.saturating_sub(last.elapsed()));
            }
            let mut pointer = None;
            for ask in first.into_iter().chain(asks.try_iter()) {
                if let Ask::Pointer(x, y) = ask {
                    pointer = Some((x, y));
                } else {
                    if let Some((x, y)) = pointer.take() {
                        self.answer(Ask::Pointer(x, y));
                    }
                    self.answer(ask);
                }
            }
            if let Some((x, y)) = pointer {
                self.answer(Ask::Pointer(x, y));
            }
            last = Instant::now();
            next = self.turn(start.elapsed().as_secs_f64() * 1000.);
        }
    }
}

struct Shared(Entity<Boberto>);

impl Global for Shared {}

/// What the views draw of him.
pub(crate) struct Boberto {
    ask: flume::Sender<Ask>,
    /// Him now, in the box `arke_boberto::BOX` says.
    pub(crate) picture: Option<Arc<RenderImage>>,
    pub(crate) catalog: Rc<Catalog>,
    pub(crate) state: Rc<State>,
    /// What he is doing or wearing, for the line under him.
    pub(crate) doing: String,
    /// The Studio has him.
    pub(crate) staged: bool,
    art: HashMap<Art, Option<Arc<RenderImage>>>,
    /// The choices the engine has, as the settings keep them.
    kept: Choices,
    /// Counts what changed of him other than his picture.
    pub(crate) changes: u64,
    unseen: u32,
    hidden: bool,
    still: bool,
    size: (f32, f32),
    look: Option<[Rgba; 3]>,
    _settings: Option<Subscription>,
}

fn css(c: Rgba) -> String {
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round();
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(c.r) as u8,
        byte(c.g) as u8,
        byte(c.b) as u8
    )
}

impl Boberto {
    /// The one he is, started the first time a view wants him.
    pub(crate) fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let shared = cx.new(Self::start);
        cx.set_global(Shared(shared.clone()));
        shared
    }

    fn start(cx: &mut Context<Self>) -> Self {
        let settings = SettingsStore::try_global(cx);
        let kept = settings
            .as_ref()
            .map_or_default(|s| s.read(cx).settings.boberto.clone());
        let (ask, asks) = flume::unbounded();
        // No engine in the tests: they put in what they need of it.
        if !cfg!(test) {
            let (news, heard) = flume::unbounded();
            let choices = kept.clone();
            let started = std::thread::Builder::new()
                .name("boberto".into())
                .stack_size(4 << 20)
                .spawn(move || match Host::new(choices, news) {
                    Ok(host) => host.run(&asks),
                    Err(e) => log::warn!("Boberto couldn't start: {e}"),
                });
            if let Err(e) = started {
                log::warn!("Boberto has no thread: {e}");
            }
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
            catalog: Rc::default(),
            state: Rc::default(),
            doing: String::new(),
            staged: false,
            art: HashMap::new(),
            kept,
            changes: 0,
            unseen: 0,
            hidden: false,
            still: false,
            size: (5., 1.),
            look: None,
            _settings: settings.map(|s| cx.observe(&s, Self::settings_changed)),
        }
    }

    /// The choices of the settings are others (a reset, another process): his from now on.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the signature `observe` asks for"
    )]
    fn settings_changed(&mut self, settings: Entity<SettingsStore>, cx: &mut Context<Self>) {
        let chosen = &settings.read(cx).settings.boberto;
        if *chosen != self.kept {
            self.kept.clone_from(chosen);
            self.tell(Ask::Restart(self.kept.clone()));
        }
    }

    fn tell(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        if !matches!(news, News::Picture(_)) {
            self.changes += 1;
        }
        match news {
            News::Picture(picture) => {
                if let Some(old) = std::mem::replace(&mut self.picture, picture) {
                    crate::media::drop_image_later(old, cx);
                }
                self.unseen += 1;
                if self.unseen > UNSEEN {
                    self.set_hidden(true);
                }
            }
            News::Catalog(catalog) => self.catalog = Rc::new(*catalog),
            News::State(state) => self.state = Rc::new(*state),
            News::Doing(doing) => self.doing = doing,
            News::Art(art, image) => {
                if let Some(Some(old)) = self.art.insert(art, image) {
                    crate::media::drop_image_later(old, cx);
                }
            }
            News::Choices(choices) => {
                if choices != self.kept {
                    self.kept.clone_from(&choices);
                    if let Some(store) = SettingsStore::try_global(cx) {
                        cx.defer(move |cx| {
                            store.update(cx, |s, cx| s.update(|st| st.boberto = choices, cx));
                        });
                    }
                }
            }
        }
    }

    pub(crate) fn set_hidden(&mut self, hidden: bool) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.tell(Ask::Hidden(hidden));
        }
    }

    /// A view draws him, `unit` for each of his units on a screen of `scale`.
    pub(crate) fn seen(&mut self, unit: f32, scale: f32, cx: &mut Context<Self>) {
        self.unseen = 0;
        // His first picture is made even behind another window.
        self.set_hidden(self.picture.is_some() && cx.active_window().is_none());
        let still = !crate::motion::enabled();
        if self.still != still {
            self.still = still;
            self.tell(Ask::Still(still));
        }
        if self.size != (unit, scale) {
            self.size = (unit, scale);
            self.tell(Ask::Size(unit, scale));
        }
        let look = [theme::signal(), theme::text(), theme::paper()];
        if self.look != Some(look) {
            self.look = Some(look);
            let [accent, text, paper] = look.map(css);
            let colors = BTreeMap::from([
                ("--accent", accent),
                ("--t1", text.clone()),
                ("--text", text),
                ("--s1", paper.clone()),
                ("--s3", paper),
                ("--violet", "#818cf8".to_owned()),
            ]);
            self.tell(Ask::Theme(colors));
            // The scenes are in the theme's colors.
            let old: Vec<Art> = self
                .art
                .keys()
                .filter(|art| matches!(art, Art::Back(..) | Art::Border(..)))
                .cloned()
                .collect();
            for art in old {
                if let Some(Some(image)) = self.art.remove(&art) {
                    crate::media::drop_image_later(image, cx);
                }
            }
        }
    }

    /// No window is in front, or one is again.
    pub(crate) fn windows_changed(&mut self, cx: &App) {
        self.set_hidden(cx.active_window().is_none());
    }

    pub(crate) fn pointer(&self, x: f32, y: f32) {
        self.tell(Ask::Pointer(x, y));
    }

    pub(crate) fn leave(&self) {
        self.tell(Ask::Leave);
    }

    pub(crate) fn click(&self, x: f32, y: f32) {
        self.tell(Ask::Click(x, y));
    }

    /// On the Studio's stage at `unit`, or back in the sidebar.
    pub(crate) fn stage(&mut self, unit: Option<f32>) {
        self.changes += 1;
        self.staged = unit.is_some();
        self.tell(Ask::Stage(unit));
    }

    /// One of the engine's own methods.
    pub(crate) fn call(&self, method: &'static str, args: Value) {
        self.tell(Ask::Call(method, args));
    }

    pub(crate) fn try_out(&self, what: &'static str) {
        self.tell(Ask::Try(what));
    }

    /// What he keeps now, for [`Self::restart`].
    pub(crate) fn choices(&self) -> Choices {
        self.kept.clone()
    }

    /// As he was with `choices`; none are the first ones.
    pub(crate) fn restart(&self, choices: Choices) {
        self.tell(Ask::Restart(choices));
    }

    /// A drawing of the engine's; `None` until it is made, which this asks for.
    pub(crate) fn art(
        &mut self,
        art: Art,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if let Some(image) = self.art.get(&art) {
            return image.clone();
        }
        // Scenes of the sizes a window had while it was resized.
        if self.art.len() > 200 {
            for (_, image) in self.art.drain() {
                if let Some(image) = image {
                    crate::media::drop_image_later(image, cx);
                }
            }
        }
        self.art.insert(art.clone(), None);
        self.tell(Ask::Art(art, scale));
        None
    }

    /// The engine's lists and state, made here and now, for a test of what draws them.
    #[cfg(test)]
    pub(crate) fn fill_for_test(&mut self, cx: &mut Context<Self>) {
        let engine = Engine::new(self.kept.clone(), 5., 1.).unwrap();
        self.catalog = Rc::new(engine.catalog().unwrap());
        self.state = Rc::new(engine.state().unwrap());
        self.changes += 1;
        cx.notify();
    }
}
