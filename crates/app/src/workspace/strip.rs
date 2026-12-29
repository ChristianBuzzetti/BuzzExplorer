// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The strip in the window's title row: the song playing, how busy the computer is, its network,
//! Bluetooth, screen, sound and battery, and the time.
//!
//! One thread reads it all ([`StatusFeed`]) for every window, and only while one of them is in
//! front: behind other programs nothing is asked of the system. The strip is a view of its own over
//! the title row, so that what moves in it draws nothing else again; it shows as much as fits
//! between what the row has and the window's buttons, the least needed going first.

use std::sync::Arc;
use std::time::{Duration, Instant};

use arke_platform::status::{Ask, Network, Playing, Status, Volume};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, ObjectFit, Pixels, Render,
    RenderImage, ScrollEvent, SharedString, Subscription, Task, Window, div, img, prelude::*, px,
    relative, svg,
};

use super::Workspace;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::redraw::Stores;
use crate::settings::SettingsStore;
use crate::theme;
use crate::workspace::TooltipBelowExt as _;

/// How often the computer is read while a window is in front.
const EVERY: Duration = Duration::from_secs(2);
/// How long one picture of the bars beside a song stands.
const BEAT: Duration = Duration::from_millis(110);
/// One turn of the wheel over the sound or the screen changes it by so many percent.
const STEP: i8 = 4;
/// Covers are kept this large, in pixels.
const COVER: u32 = 48;

/// What the reading thread is told.
enum Order {
    Do(Ask),
    /// Read on, or rest until told again.
    Run(bool),
}

/// `ask` with the steps of the same thing that came after it, and the order after those.
fn all_at_once(mut ask: Ask, told: &flume::Receiver<Order>) -> (Ask, Option<Order>) {
    while let Ok(order) = told.try_recv() {
        match order {
            Order::Do(next) => match ask.with(next) {
                Some(both) => ask = both,
                None => return (ask, Some(Order::Do(next))),
            },
            Order::Run(on) => return (ask, Some(Order::Run(on))),
        }
    }
    (ask, None)
}

/// A song's cover as it came, and as it is drawn (`None` when it can't be read).
type Cover = (Arc<Vec<u8>>, Option<Arc<RenderImage>>);

/// The computer as last read, for every window's strip.
pub(crate) struct StatusFeed {
    status: Status,
    cover: Option<Cover>,
    date: String,
    time: String,
    orders: Option<flume::Sender<Order>>,
    running: bool,
    listens: Option<Task<()>>,
    /// The volume just changed: its bar shows until this ends.
    turned: Option<Task<()>>,
}

struct Feed(Entity<StatusFeed>);

impl gpui::Global for Feed {}

/// `bytes` as a small square picture.
fn small_cover(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let picture = arke_core::thumbs::decode_cover(bytes, (COVER, COVER)).ok()?;
    crate::media::to_render_image(picture)
}

impl StatusFeed {
    /// The one feed, made with the first strip.
    pub(crate) fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(feed) = cx.try_global::<Feed>() {
            return feed.0.clone();
        }
        let feed = cx.new(|_| Self {
            status: Status::default(),
            cover: None,
            date: String::new(),
            time: String::new(),
            orders: None,
            running: false,
            listens: None,
            turned: None,
        });
        cx.set_global(Feed(feed.clone()));
        feed
    }

    /// Reads on while `on`: a window with the strip is in front.
    fn run(&mut self, on: bool, cx: &mut Context<Self>) {
        // Tests say what the computer is ([`Self::take`]).
        if cfg!(test) || on == self.running {
            return;
        }
        self.running = on;
        if self.orders.is_none() && on {
            self.start(cx);
        }
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Run(on));
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let (orders, told) = flume::unbounded::<Order>();
        let (readings, heard) = flume::unbounded();
        crate::explorer::spawn_thread("status-strip", move || {
            let mut reader = crate::platform::sys::StatusReader::new();
            let mut running = true;
            let mut status = Status::default();
            let mut due = Instant::now();
            loop {
                let order = if running {
                    match told.recv_deadline(due) {
                        Ok(order) => Some(order),
                        Err(flume::RecvTimeoutError::Timeout) => None,
                        Err(flume::RecvTimeoutError::Disconnected) => return,
                    }
                } else {
                    match told.recv() {
                        Ok(order) => Some(order),
                        Err(_) => return,
                    }
                };
                match order {
                    Some(Order::Do(ask)) => {
                        let (ask, then) = all_at_once(ask, &told);
                        reader.ask(ask);
                        reader.read_after(ask, &mut status);
                        if let Some(Order::Run(on)) = then {
                            running = on;
                        } else if let Some(Order::Do(ask)) = then {
                            reader.ask(ask);
                            reader.read_after(ask, &mut status);
                        }
                    }
                    Some(Order::Run(on)) => {
                        running = on;
                        due = Instant::now();
                        continue;
                    }
                    None => {
                        status = reader.read();
                        due = Instant::now() + EVERY;
                    }
                }
                if readings.send(status.clone()).is_err() {
                    return;
                }
            }
        });
        self.orders = Some(orders);
        let listens = cx.spawn(async move |this, cx| {
            while let Ok(status) = heard.recv_async().await {
                let fresh = this.update(cx, |feed, cx| feed.take(status, cx));
                let Ok(fresh) = fresh else {
                    return;
                };
                let Some(bytes) = fresh else {
                    continue;
                };
                let source = Arc::clone(&bytes);
                let picture = crate::ask::on_thread("cover", move || small_cover(&source)).await;
                let kept = this.update(cx, |feed, cx| {
                    feed.cover = Some((bytes, picture.flatten()));
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
        });
        drop(self.listens.replace(listens));
    }

    /// The computer is as `status` says. The song's cover when it is one not seen yet.
    pub(crate) fn take(&mut self, status: Status, cx: &mut Context<Self>) -> Option<Arc<Vec<u8>>> {
        let (date, time) = crate::platform::sys::status_clock(&rust_i18n::locale());
        if status != self.status || time != self.time || date != self.date {
            (self.date, self.time) = (date, time);
            let before = std::mem::replace(&mut self.status, status).volume;
            if before.is_some() && self.status.volume.is_some() && before != self.status.volume {
                self.turned = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(LEVEL_TIME).await;
                    let _ = this.update(cx, |feed, cx| {
                        feed.turned = None;
                        cx.notify();
                    });
                }));
            }
            cx.notify();
        }
        let cover = self.status.playing.as_ref().and_then(|p| p.cover.as_ref());
        match (cover, &self.cover) {
            (None, _) => {
                self.cover = None;
                None
            }
            (Some(new), Some((known, _))) if Arc::ptr_eq(new, known) => None,
            (Some(new), _) => Some(Arc::clone(new)),
        }
    }

    fn ask(&self, ask: Ask) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(Order::Do(ask));
        }
    }
}

/// The parts of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Clock,
    Song,
    Battery,
    Sound,
    Network,
    Load,
    Bluetooth,
    Screen,
}

/// The most room a song takes, and what it takes with its title, at 100%.
const SONG: f32 = 236.;
const TITLED: f32 = 140.;
/// How long the volume's bar stays after a change.
const LEVEL_TIME: Duration = Duration::from_millis(1800);
/// The room between two groups of the strip.
const GAP: f32 = 8.;

impl Part {
    /// By how much each is needed.
    const ALL: [Self; 8] = [
        Self::Clock,
        Self::Song,
        Self::Battery,
        Self::Sound,
        Self::Network,
        Self::Load,
        Self::Bluetooth,
        Self::Screen,
    ];
    /// Which of them grow first where there is room.
    const GROW: [Self; 4] = [Self::Song, Self::Battery, Self::Load, Self::Clock];

    /// How wide it is at 100%: whole, or with only what is needed of it.
    const fn width(self, whole: bool) -> f32 {
        match (self, whole) {
            // With the date, or the time alone.
            (Self::Clock, true) => 122.,
            (Self::Clock, false) => 44.,
            // With its title, or its cover and bars.
            (Self::Song, true) => TITLED,
            (Self::Song, false) => 58.,
            // With its percent, or the picture of it alone.
            (Self::Battery, true) => 72.,
            // In figures, or as two small bars.
            (Self::Load, true) => 142.,
            (Self::Battery | Self::Load, false) => 34.,
            // With its bar and percent, right after it changed.
            (Self::Sound, true) => 128.,
            (Self::Sound, false) | (Self::Network | Self::Bluetooth | Self::Screen, _) => 26.,
        }
    }

    /// What it is drawn in one frame with.
    const fn group(self) -> u8 {
        match self {
            Self::Song => 0,
            Self::Load => 1,
            Self::Network | Self::Bluetooth | Self::Screen | Self::Sound | Self::Battery => 2,
            Self::Clock => 3,
        }
    }

    fn there(self, status: &Status) -> bool {
        match self {
            Self::Clock | Self::Network => true,
            Self::Song => status.playing.is_some(),
            Self::Battery => status.battery.is_some(),
            Self::Sound => status.volume.is_some(),
            Self::Load => status.processor.is_some() && status.memory.is_some(),
            Self::Bluetooth => status.bluetooth.is_some(),
            Self::Screen => status.brightness.is_some(),
        }
    }
}

/// The parts shown, each whole or not, and how wide the song is among them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Fit {
    parts: Vec<(Part, bool)>,
    song: f32,
}

impl Fit {
    fn width(&self) -> f32 {
        let mut groups: Vec<u8> = self.parts.iter().map(|(part, _)| part.group()).collect();
        groups.sort_unstable();
        groups.dedup();
        #[expect(clippy::cast_precision_loss, reason = "a few groups")]
        let gaps = groups.len().saturating_sub(1) as f32 * GAP;
        // The frame of the group of icons.
        let frame = if groups.contains(&2) { 8. } else { 0. };
        let parts: f32 = self.parts.iter().map(|(p, whole)| p.width(*whole)).sum();
        parts + gaps + frame
    }

    fn whole(&self, part: Part) -> Option<bool> {
        self.parts
            .iter()
            .find_map(|&(p, whole)| (p == part).then_some(whole))
    }

    /// The volume whole, if there is room once the song and the load are small. Those are to its
    /// left: what is to its right stays as it is, and so its picture stays under the pointer.
    fn grow_sound(&mut self, room: f32) {
        let before = self.parts.clone();
        for (part, whole) in &mut self.parts {
            *whole |= *part == Part::Sound;
        }
        for small in [Part::Song, Part::Load] {
            if self.width() <= room {
                return;
            }
            for (part, whole) in &mut self.parts {
                *whole &= *part != small;
            }
        }
        if self.width() > room {
            self.parts = before;
        }
    }

    /// The parts of `status` in `room` (at 100%). All of them small rather than some of them
    /// whole; the least needed go when even so there is no room. The volume `turned` just now is
    /// whole too where it can be.
    fn new(status: &Status, room: f32, turned: bool) -> Self {
        let mut fit = Self::default();
        for part in Part::ALL.into_iter().filter(|part| part.there(status)) {
            fit.parts.push((part, false));
            if fit.width() > room {
                fit.parts.pop();
            }
        }
        for part in Part::GROW {
            let Some(ix) = fit.parts.iter().position(|&(p, _)| p == part) else {
                continue;
            };
            fit.parts[ix].1 = true;
            if fit.width() > room {
                fit.parts[ix].1 = false;
            }
        }
        if turned {
            fit.grow_sound(room);
        }
        fit.song = match fit.whole(Part::Song) {
            Some(true) => (TITLED + room - fit.width()).min(SONG),
            _ => Part::Song.width(false),
        };
        fit
    }
}

/// How wide the strip is with all it has to say, for the title row to leave it that room.
pub(crate) fn wanted(cx: &App) -> Pixels {
    let shown = SettingsStore::try_global(cx).is_some_and(|s| s.read(cx).settings.status_strip);
    let Some(feed) = cx.try_global::<Feed>().filter(|_| shown) else {
        return px(0.);
    };
    let all = Fit::new(&feed.0.read(cx).status, f32::MAX, false);
    theme::scaled_px(all.width() + SONG - TITLED) + theme::s_16()
}

/// The strip of one window.
pub(crate) struct Strip {
    feed: Entity<StatusFeed>,
    /// How much room the title row has for it, at 100%.
    room: f32,
    /// What fits in it.
    fit: Fit,
    /// The pointer is over the song (1), or a button on it (the bits after): each of those takes
    /// the pointer from the song under it.
    hovered: u8,
    beat: u32,
    next: Option<Task<()>>,
    _follows: Vec<Subscription>,
}

impl Strip {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let feed = StatusFeed::shared(cx);
        let mut follows = crate::redraw::follow(Stores::SETTINGS, cx);
        follows.push(cx.observe(&feed, |_, _, cx| cx.notify()));
        follows.push(cx.observe_window_activation(window, |_, _, cx| cx.notify()));
        Self {
            feed,
            room: 0.,
            fit: Fit::default(),
            hovered: 0,
            beat: 0,
            next: None,
            _follows: follows,
        }
    }

    /// The window has `room` for it, at 100%.
    pub(super) fn set_room(&mut self, room: f32) {
        self.room = room;
    }

    fn part(
        &self,
        (part, whole): (Part, bool),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let feed = self.feed.read(cx);
        let status = feed.status.clone();
        Some(match part {
            Part::Clock => div()
                .id("strip-clock")
                .debug_selector(|| "strip-clock".to_owned())
                .flex()
                .flex_none()
                .justify_end()
                .w(theme::scaled_px(Part::Clock.width(whole)))
                .gap(theme::s_6())
                .whitespace_nowrap()
                .when(whole, |d| {
                    d.child(
                        div()
                            .text_color(theme::text_muted())
                            .child(feed.date.clone()),
                    )
                })
                .when(!whole, |d| {
                    d.tooltip_below(SharedString::from(feed.date.clone()))
                })
                .child(div().font_weight(theme::FW_STRONG).child(feed.time.clone()))
                .into_any_element(),
            Part::Song => self.song(status.playing.as_ref()?, whole, window, cx),
            Part::Battery => {
                let battery = status.battery?;
                let low = battery.percent <= 15 && !battery.plugged;
                let tone = if low { theme::danger() } else { theme::text() };
                let text = format!("{} %", battery.percent);
                let tip = if battery.plugged {
                    t!("strip.battery_plugged", percent = battery.percent)
                } else {
                    t!("strip.battery", percent = battery.percent)
                };
                Self::link(
                    "strip-battery",
                    "ms-settings:batterysaver",
                    tip.into_owned(),
                    cx,
                )
                .w(theme::scaled_px(Part::Battery.width(whole)))
                .gap(theme::s_6())
                .child(cell(battery.percent, battery.plugged, tone))
                .when(whole, |d| d.child(div().text_color(tone).child(text)))
                .into_any_element()
            }
            Part::Load => {
                let (processor, memory) = (status.processor?, status.memory?);
                let tip = format!("CPU {processor} % · RAM {memory} %");
                framed("strip-load")
                    .w(theme::scaled_px(Part::Load.width(whole)))
                    .justify_center()
                    .gap(if whole { theme::s_12() } else { theme::s_4() })
                    .whitespace_nowrap()
                    .a11y(gpui::Role::Group, tip.clone())
                    .tooltip_below(SharedString::from(tip))
                    .children(
                        [("CPU", processor), ("RAM", memory)].map(|(name, percent)| {
                            if whole {
                                load(name, percent).into_any_element()
                            } else {
                                level(percent).into_any_element()
                            }
                        }),
                    )
                    .into_any_element()
            }
            Part::Network => Self::network(&status.network, cx),
            Part::Bluetooth => {
                let on = status.bluetooth?;
                let tip = if on {
                    t!("strip.bluetooth_on")
                } else {
                    t!("strip.bluetooth_off")
                };
                Self::link(
                    "strip-bluetooth",
                    "ms-settings:bluetooth",
                    tip.into_owned(),
                    cx,
                )
                .child(glyph(Icon::Bluetooth, on))
                .into_any_element()
            }
            Part::Screen => {
                let tip = t!("strip.brightness", percent = status.brightness?).into_owned();
                Self::link("strip-screen", "ms-settings:display", tip, cx)
                    .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                        this.turned(e, Ask::Brightness, cx);
                    }))
                    .child(glyph(Icon::Sun, true))
                    .into_any_element()
            }
            Part::Sound => Self::sound(status.volume?, whole, cx),
        })
    }

    fn network(network: &Network, cx: &mut Context<Self>) -> AnyElement {
        let (icon, tip, on) = match network {
            Network::Offline => (Icon::Wifi, t!("strip.offline").into_owned(), false),
            Network::Wireless(name, _) | Network::Wired(name) if name.is_empty() => {
                (Icon::Globe, t!("strip.online").into_owned(), true)
            }
            Network::Wireless(name, _) => (Icon::Wifi, name.clone(), true),
            Network::Wired(name) => (Icon::Globe, name.clone(), true),
        };
        Self::link("strip-network", "ms-settings:network-status", tip, cx)
            .child(glyph(icon, on))
            .into_any_element()
    }

    fn sound(volume: Volume, whole: bool, cx: &Context<Self>) -> AnyElement {
        let tip = if volume.muted {
            t!("strip.muted").into_owned()
        } else {
            t!("strip.volume", percent = volume.percent).into_owned()
        };
        let icon = if volume.muted || volume.percent == 0 {
            Icon::VolumeMuted
        } else {
            Icon::Volume
        };
        pressable("strip-sound", tip)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.feed.read(cx).ask(Ask::Mute);
            }))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                this.turned(e, Ask::Volume, cx);
            }))
            .w(theme::scaled_px(Part::Sound.width(whole)))
            // Before the picture, which stays under the pointer that turns it.
            .when(whole, |d| {
                let percent = if volume.muted { 0 } else { volume.percent };
                d.gap(theme::s_6()).child(loudness(percent))
            })
            .child(glyph(icon, !volume.muted))
            .into_any_element()
    }

    /// A part that opens a page of the system's settings.
    fn link(
        id: &'static str,
        page: &'static str,
        tip: String,
        _: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        pressable(id, tip)
            .on_click(move |_: &ClickEvent, _, cx| super::update_page::open_url(page, cx))
    }

    fn turned(&self, e: &ScrollEvent, ask: fn(i8) -> Ask, cx: &mut Context<Self>) {
        let up = e.delta.pixel_delta(px(1.)).y;
        if up != px(0.) {
            let by = if up > px(0.) { STEP } else { -STEP };
            self.feed.read(cx).ask(ask(by));
            cx.stop_propagation();
        }
    }

    fn over_song(&mut self, bit: u8, on: bool, cx: &mut Context<Self>) {
        let was = self.hovered;
        if on {
            self.hovered |= 1 << bit;
        } else {
            self.hovered &= !(1 << bit);
        }
        if self.hovered != was {
            cx.notify();
        }
    }

    /// The song: its cover, title and artist, and bars that move with it; under the pointer, the
    /// buttons instead of the bars.
    fn song(
        &self,
        song: &Playing,
        titled: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let cover = self
            .feed
            .read(cx)
            .cover
            .as_ref()
            .and_then(|(_, c)| c.clone());
        let side = theme::scaled_px(20.);
        let text = if song.artist.is_empty() {
            song.title.clone()
        } else {
            format!("{} · {}", song.title, song.artist)
        };
        let button = |id: &'static str, icon: Icon, name: String, ask: Ask| {
            let bit = match ask {
                Ask::Previous => 1,
                Ask::PlayPause => 2,
                _ => 3,
            };
            pressable(id, name)
                .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                    this.over_song(bit, *on, cx);
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.feed.read(cx).ask(ask);
                }))
                .child(glyph(icon, true))
        };
        let play = || {
            let (icon, name) = if song.on {
                (Icon::Pause, t!("strip.pause"))
            } else {
                (Icon::PlayBadge, t!("strip.play"))
            };
            button("strip-play", icon, name.into_owned(), Ask::PlayPause)
        };
        let moves = song.on && crate::motion::enabled() && window.is_window_active();
        framed("strip-song")
            .a11y(gpui::Role::Group, text.clone())
            .when(!titled, |d| {
                d.tooltip_below(SharedString::from(text.clone()))
            })
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.over_song(0, *on, cx);
            }))
            .w(theme::scaled_px(self.fit.song))
            .pl(theme::scaled_px(3.))
            .pr(theme::s_8())
            .gap(theme::s_8())
            .child(
                div()
                    .size(side)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::r_4())
                    .overflow_hidden()
                    .bg(theme::wash_strong())
                    .map(|d| match cover {
                        Some(cover) => d.child(
                            img(cover)
                                .size(side)
                                .object_fit(ObjectFit::Cover)
                                .rounded(theme::r_4()),
                        ),
                        None => d.child(glyph(Icon::PlayBadge, true)),
                    }),
            )
            .when(titled, |d| {
                d.child(div().flex_1().min_w_0().truncate().child(text))
            })
            .map(|d| {
                if self.hovered != 0 && !titled {
                    d.child(play())
                } else if self.hovered != 0 {
                    d.child(button(
                        "strip-previous",
                        Icon::SkipBack,
                        t!("strip.previous").into_owned(),
                        Ask::Previous,
                    ))
                    .child(play())
                    .child(button(
                        "strip-next",
                        Icon::SkipForward,
                        t!("strip.next").into_owned(),
                        Ask::Next,
                    ))
                } else {
                    d.child(bars(if moves { Some(self.beat) } else { None }))
                }
            })
            .into_any_element()
    }
}

/// The bars beside a song at `beat`; low and still for one that is paused.
fn bars(beat: Option<u32>) -> impl IntoElement {
    let most = 14.;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::scaled_px(2.))
        .h(theme::scaled_px(most))
        .children(
            [(0.9_f32, 0.), (1.3, 1.7), (0.7, 3.1), (1.1, 4.4)].map(|(speed, from)| {
                let high = beat.map_or(0.2, |beat| {
                    #[expect(clippy::cast_precision_loss, reason = "it starts again long before")]
                    let at = (beat % 6000) as f32;
                    (at * speed).mul_add(0.9, from).sin().mul_add(0.36, 0.58)
                });
                div()
                    .w(theme::scaled_px(2.))
                    .h(theme::scaled_px(most * high))
                    .rounded(theme::R_FULL)
                    .bg(theme::signal())
            }),
        )
}

/// A battery `percent` full.
fn cell(percent: u8, plugged: bool, tone: gpui::Rgba) -> impl IntoElement {
    let fill = if plugged { theme::signal() } else { tone };
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(
            div()
                .w(theme::scaled_px(20.))
                .h(theme::scaled_px(10.))
                .p(theme::scaled_px(1.5))
                .rounded(theme::scaled_px(3.))
                .border_1()
                .border_color(theme::text_muted())
                .child(
                    div()
                        .h_full()
                        .w(relative(f32::from(percent.min(100)) / 100.))
                        .rounded(theme::scaled_px(1.))
                        .bg(fill),
                ),
        )
        .child(
            div()
                .w(theme::scaled_px(2.))
                .h(theme::scaled_px(4.))
                .bg(theme::text_muted()),
        )
}

/// `name` and its percent, as wide for 9 as for 100.
fn load(name: &'static str, percent: u8) -> impl IntoElement {
    let tone = if percent >= 90 {
        theme::danger()
    } else {
        theme::text()
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::s_4())
        .child(
            div()
                .text_size(theme::fs_11())
                .text_color(theme::text_subtle())
                .child(name),
        )
        .child(
            div()
                .w(theme::scaled_px(29.))
                .flex()
                .justify_end()
                .text_color(tone)
                .child(format!("{percent}%")),
        )
}

/// `percent` as a small upright bar.
fn level(percent: u8) -> impl IntoElement {
    let tone = if percent >= 90 {
        theme::danger()
    } else {
        theme::signal()
    };
    div()
        .w(theme::scaled_px(5.))
        .h(theme::scaled_px(14.))
        .flex()
        .flex_col()
        .justify_end()
        .rounded(theme::R_FULL)
        .overflow_hidden()
        .bg(theme::wash_strong())
        .child(
            div()
                .w_full()
                .h(relative(f32::from(percent.min(100)) / 100.))
                .rounded(theme::R_FULL)
                .bg(tone),
        )
}

/// The volume as a bar and its percent, as wide for 9 as for 100.
fn loudness(percent: u8) -> impl IntoElement {
    div()
        .id("strip-loudness")
        .debug_selector(|| "strip-loudness".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::s_6())
        .child(
            div()
                .w(theme::scaled_px(52.))
                .h(theme::scaled_px(5.))
                .rounded(theme::R_FULL)
                .overflow_hidden()
                .bg(theme::wash_strong())
                .child(
                    div()
                        .h_full()
                        .w(relative(f32::from(percent.min(100)) / 100.))
                        .rounded(theme::R_FULL)
                        .bg(theme::signal()),
                ),
        )
        .child(
            div()
                .w(theme::scaled_px(36.))
                .flex()
                .justify_end()
                .font_weight(theme::FW_STRONG)
                .child(format!("{percent} %")),
        )
}

/// The frame of a group of the strip.
fn framed(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_none()
        .items_center()
        .h(theme::scaled_px(28.))
        .rounded(theme::r_8())
        .bg(theme::wash())
        .border_1()
        .border_color(theme::line())
}

fn glyph(icon: Icon, on: bool) -> impl IntoElement {
    svg()
        .path(icon.path())
        .flex_none()
        .size(theme::icon())
        .text_color(if on {
            theme::text_muted()
        } else {
            theme::text_subtle()
        })
}

/// A part to press, called `name`.
fn pressable(id: &'static str, name: String) -> gpui::Stateful<gpui::Div> {
    let name = SharedString::from(name);
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .a11y_button(name.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(theme::scaled_px(22.))
        .w(theme::scaled_px(26.))
        .rounded(theme::r_4())
        .cursor_pointer()
        .whitespace_nowrap()
        // The title row under it drags the window: a press here would never be a click.
        .occlude()
        .hover(|s| s.bg(theme::wash_strong()))
        .tooltip_below(name)
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        let front = window.is_window_active();
        if front || cx.active_window().is_none() {
            self.feed.update(cx, |feed, cx| feed.run(front, cx));
        }
        let feed = self.feed.read(cx);
        let (status, turned) = (feed.status.clone(), feed.turned.is_some());
        self.fit = Fit::new(&status, self.room, turned);
        if status.playing.is_none() {
            self.hovered = 0;
        }
        let plays = status.playing.as_ref().is_some_and(|p| p.on);
        if front
            && plays
            && self.hovered == 0
            && self.fit.whole(Part::Song).is_some()
            && crate::motion::enabled()
            && !cfg!(test)
        {
            let next = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BEAT).await;
                while let Some(wait) = crate::calm::wait() {
                    cx.background_executor().timer(wait).await;
                }
                let _ = this.update(cx, |this, cx| {
                    this.beat = this.beat.wrapping_add(1);
                    cx.notify();
                });
            });
            drop(self.next.replace(next));
        }
        // As on Nock: the song first, the clock last, and what belongs together in one frame.
        let mut shown = |part: Part| {
            let whole = self.fit.whole(part)?;
            self.part((part, whole), window, cx)
        };
        let song = shown(Part::Song);
        let load = shown(Part::Load);
        let icons: Vec<AnyElement> = [
            Part::Network,
            Part::Bluetooth,
            Part::Screen,
            Part::Sound,
            Part::Battery,
        ]
        .into_iter()
        .filter_map(&mut shown)
        .collect();
        let clock = shown(Part::Clock);
        let icons = (!icons.is_empty()).then(|| {
            framed("strip-icons")
                .px(theme::scaled_px(3.))
                .children(icons)
                .into_any_element()
        });
        div()
            .id("status-strip")
            .debug_selector(|| "status-strip".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .gap(theme::scaled_px(GAP))
            .text_size(theme::fs_12())
            .text_color(theme::text())
            .children(song)
            .children(load)
            .children(icons)
            .children(clock)
    }
}

impl Workspace {
    /// The strip, before the window's buttons, as wide as what the title row has free.
    pub(super) fn render_status_strip(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !SettingsStore::global(cx).read(cx).settings.status_strip {
            return None;
        }
        let caption = theme::h_ctl() * 3. + theme::s_2() * 2. + theme::s_8() * 2.;
        let width = window.viewport_size().width;
        // Where what the row already has ends.
        let taken: Pixels = if Self::tabs_in_title(cx) {
            let side = usize::from(self.strip_parts().1.is_some());
            self.strips[side].scroll.bounds().right() + theme::h_ctl() * 2.
        } else {
            let (inset, search) = crate::explorer::title_search_place(window, cx)?;
            let lead = if theme::sidebar_gone() {
                px(0.)
            } else {
                theme::sidebar_width()
            };
            lead + inset + search
        };
        // The operations button comes and goes there.
        let ops = theme::h_ctl() * 2.;
        let room = (width - caption - taken - ops - theme::s_12()) / theme::scaled_px(1.);
        self.strip.update(cx, |strip, _| strip.set_room(room));
        (room > Part::Clock.width(false)).then(|| {
            div()
                .absolute()
                .top_0()
                .right(caption + ops)
                .h(theme::h_bar())
                .child(self.strip.clone())
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_it_small_rather_than_some_of_it_whole() {
        let status = Status {
            processor: Some(10),
            memory: Some(50),
            volume: Some(Volume {
                percent: 40,
                muted: false,
            }),
            playing: Some(Playing::default()),
            ..Status::default()
        };
        let small = |room| Fit::new(&status, room, false);
        let names = |fit: &Fit| fit.parts.iter().map(|p| p.0).collect::<Vec<_>>();
        let every = [
            Part::Clock,
            Part::Song,
            Part::Sound,
            Part::Network,
            Part::Load,
        ];
        assert_eq!(names(&small(44.)), [Part::Clock]);
        assert_eq!(names(&small(110.)), [Part::Clock, Part::Song]);
        // 44 + 58 + 26 + 26 + 34, three gaps and the icons' frame.
        let tight = small(220.);
        assert_eq!(names(&tight), every);
        assert!(tight.parts.iter().all(|p| !p.1));
        assert_eq!(names(&small(219.)), every[..4]);
        // The title comes back first, and takes what is left over.
        let more = small(320.);
        assert_eq!(more.whole(Part::Song), Some(true));
        assert_eq!(more.whole(Part::Load), Some(false));
        assert!((more.song - (TITLED + 18.)).abs() < 0.01);
        let all = small(2000.);
        assert!(
            all.parts
                .iter()
                .all(|p| p.1 || Part::GROW.iter().all(|g| *g != p.0))
        );
        assert_eq!(all.song.to_bits(), SONG.to_bits());
        for room in 44_u16..700 {
            assert!(small(f32::from(room)).width() <= f32::from(room), "{room}");
            let turned = Fit::new(&status, f32::from(room), true);
            assert!(turned.width() <= f32::from(room), "{room}");
        }
    }
}
