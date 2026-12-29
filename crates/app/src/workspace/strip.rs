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
use std::time::Duration;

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
            loop {
                let order = if running {
                    match told.recv_timeout(EVERY) {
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
                    Some(Order::Do(ask)) => reader.ask(ask),
                    Some(Order::Run(on)) => running = on,
                    None => {}
                }
                // What else came meanwhile (the wheel turns in steps) is done before it reads.
                if running && told.is_empty() && readings.send(reader.read()).is_err() {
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
            self.status = status;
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

/// The parts of the strip, the first to go when there is no room last.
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

/// The most room a song takes, at 100%.
const SONG: f32 = 236.;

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

    /// How wide it is at 100%, with the gap after it. The song takes more where there is room
    /// ([`SONG`]).
    const fn width(self) -> f32 {
        match self {
            Self::Clock => 124.,
            Self::Song => 132.,
            Self::Battery => 62.,
            Self::Load => 128.,
            Self::Sound | Self::Network | Self::Bluetooth | Self::Screen => 30.,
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

/// The parts of `status` that fit in `room` (at 100%), the most needed first, and how wide the
/// song is among them.
fn fitting(status: &Status, room: f32) -> (Vec<Part>, f32) {
    let mut left = room;
    let mut parts = Vec::new();
    for part in Part::ALL.into_iter().filter(|part| part.there(status)) {
        if part.width() <= left {
            left -= part.width();
            parts.push(part);
        }
    }
    (parts, (Part::Song.width() + left).min(SONG))
}

/// The strip of one window.
pub(crate) struct Strip {
    feed: Entity<StatusFeed>,
    /// How much room the title row has for it, at 100%.
    room: f32,
    /// How wide the song is.
    song: f32,
    hovered: bool,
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
            song: SONG,
            hovered: false,
            beat: 0,
            next: None,
            _follows: follows,
        }
    }

    /// The window has `room` for it, at 100%.
    pub(super) fn fit(&mut self, room: f32) {
        self.room = room;
    }

    fn part(&self, part: Part, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let feed = self.feed.read(cx);
        let status = feed.status.clone();
        Some(match part {
            Part::Clock => div()
                .id("strip-clock")
                .debug_selector(|| "strip-clock".to_owned())
                .flex()
                .flex_none()
                .gap(theme::s_6())
                .pl(theme::s_4())
                .whitespace_nowrap()
                .child(
                    div()
                        .text_color(theme::text_muted())
                        .child(feed.date.clone()),
                )
                .child(div().font_weight(theme::FW_STRONG).child(feed.time.clone()))
                .into_any_element(),
            Part::Song => self.song(status.playing.as_ref()?, window, cx),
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
                .gap(theme::s_4())
                .child(cell(battery.percent, battery.plugged, tone))
                .child(div().text_color(tone).child(text))
                .into_any_element()
            }
            Part::Load => {
                let (processor, memory) = (status.processor?, status.memory?);
                div()
                    .id("strip-load")
                    .debug_selector(|| "strip-load".to_owned())
                    .flex()
                    .flex_none()
                    .gap(theme::s_8())
                    .whitespace_nowrap()
                    .child(load("CPU", processor))
                    .child(load("RAM", memory))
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
            Part::Sound => Self::sound(status.volume?, cx),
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

    fn sound(volume: Volume, cx: &Context<Self>) -> AnyElement {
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

    /// The song: its cover, title and artist, and bars that move with it; under the pointer, the
    /// buttons instead of the bars.
    fn song(&self, song: &Playing, window: &Window, cx: &Context<Self>) -> AnyElement {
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
            pressable(id, name)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.feed.read(cx).ask(ask);
                }))
                .child(glyph(icon, true))
        };
        let moves = song.on && crate::motion::enabled() && window.is_window_active();
        div()
            .id("strip-song")
            .debug_selector(|| "strip-song".to_owned())
            .a11y(gpui::Role::Group, text.clone())
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.hovered = *on;
                cx.notify();
            }))
            .flex()
            .flex_none()
            .items_center()
            .w(theme::scaled_px(self.song - 8.))
            .h(theme::scaled_px(26.))
            .pl(theme::scaled_px(3.))
            .pr(theme::s_6())
            .gap(theme::s_6())
            .rounded(theme::r_8())
            .bg(theme::wash())
            .border_1()
            .border_color(theme::line())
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
            .child(div().flex_1().min_w_0().truncate().child(text))
            .map(|d| {
                if self.hovered {
                    d.child(button(
                        "strip-previous",
                        Icon::SkipBack,
                        t!("strip.previous").into_owned(),
                        Ask::Previous,
                    ))
                    .child(button(
                        "strip-play",
                        if song.on {
                            Icon::Pause
                        } else {
                            Icon::PlayBadge
                        },
                        if song.on {
                            t!("strip.pause").into_owned()
                        } else {
                            t!("strip.play").into_owned()
                        },
                        Ask::PlayPause,
                    ))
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

fn load(name: &'static str, percent: u8) -> impl IntoElement {
    let tone = if percent >= 90 {
        theme::danger()
    } else {
        theme::text()
    };
    div()
        .flex()
        .gap(theme::s_4())
        .child(div().text_color(theme::text_subtle()).child(name))
        .child(div().text_color(tone).child(format!("{percent} %")))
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
        .h(theme::scaled_px(24.))
        .min_w(theme::scaled_px(24.))
        .px(theme::s_4())
        .rounded(theme::r_4())
        .cursor_pointer()
        .whitespace_nowrap()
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
        let status = self.feed.read(cx).status.clone();
        let (fits, song) = fitting(&status, self.room);
        self.song = song;
        let plays = status.playing.as_ref().is_some_and(|p| p.on);
        if front
            && plays
            && !self.hovered
            && fits.contains(&Part::Song)
            && crate::motion::enabled()
            && !cfg!(test)
        {
            let next = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BEAT).await;
                let _ = this.update(cx, |this, cx| {
                    this.beat = this.beat.wrapping_add(1);
                    cx.notify();
                });
            });
            drop(self.next.replace(next));
        }
        // As on Nock: the song first, the clock last.
        let order = [
            Part::Song,
            Part::Load,
            Part::Network,
            Part::Bluetooth,
            Part::Screen,
            Part::Sound,
            Part::Battery,
            Part::Clock,
        ];
        let parts: Vec<AnyElement> = order
            .into_iter()
            .filter(|part| fits.contains(part))
            .filter_map(|part| self.part(part, window, cx))
            .collect();
        div()
            .id("status-strip")
            .debug_selector(|| "status-strip".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .gap(theme::s_6())
            .text_size(theme::fs_12())
            .text_color(theme::text())
            .children(parts)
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
        let room = (width - caption - taken - ops) / theme::scaled_px(1.);
        self.strip.update(cx, |strip, _| strip.fit(room));
        (room > Part::Clock.width()).then(|| {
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
    fn the_least_needed_go_first() {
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
        let narrow = Part::Song.width();
        let small = [Part::Clock, Part::Song, Part::Sound, Part::Network];
        assert_eq!(fitting(&status, 100.).0, [Part::Sound, Part::Network]);
        assert_eq!(fitting(&status, 124.), (vec![Part::Clock], narrow));
        assert_eq!(fitting(&status, 316.), (small.to_vec(), narrow));
        assert_eq!(fitting(&status, 336.), (small.to_vec(), narrow + 20.));
        let (all, song) = fitting(&status, 2000.);
        assert_eq!(all, [&small[..], &[Part::Load]].concat());
        assert_eq!(song.to_bits(), SONG.to_bits());
    }
}
