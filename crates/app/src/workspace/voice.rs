// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The voice panel, as `BuzzAgent`'s: the orb, alive, over its background, and under it what is
//! heard. The user says one of the phrases it knows and the window does it: go somewhere, select,
//! look, find. Nothing that is said changes a file. There is no voice model: Windows hears the
//! phrases itself, on this computer, and the microphone is open only between the button that
//! starts it and the one that stops it (or two minutes without a word).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use arke_core::index_query::TypeFilter;
use arke_core::voice::Phrases;
use arke_platform::orb::{Backdrop, ROOM};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    MouseMoveEvent, Render, Subscription, Window, actions, canvas, div, img, prelude::*,
};

use super::StudioTab;
use super::Workspace;
use super::settings_panel::studio::orb;
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::components::{Button, ButtonVariant, IconButton};
use crate::explorer::Order;
use crate::orb::{Drawing, Hand, Orb, Still};
use crate::settings::SettingsStore;
use crate::shell::{Heard, KnownFolder, Listening, PlaceKind, Shell, SpeechEnd};
use crate::theme;

actions!(voice, [VoiceClose]);

const CONTEXT: &str = "Voice";
/// The panel's width, and the height of the orb's part.
const WIDTH: f32 = 320.;
const STAGE: f32 = 208.;
/// The folder has to rest this long before its names are listened for.
const RESTS: Duration = Duration::from_millis(350);

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", VoiceClose, Some(CONTEXT))]);
}

pub(super) type Shown = (Entity<Voice>, Subscription);

pub(super) enum VoiceEvent {
    Closed,
    /// The Studio's tab of the orb was asked for.
    Design,
    /// The microphone was asked for: the phrases are needed.
    Start,
    /// The files shown changed: other names can be said.
    Rested,
    Said(Ask),
}

/// What a phrase asks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Ask {
    Go(PathBuf),
    /// Selects the file and shows it, without opening it.
    Show(PathBuf),
    Select(PathBuf),
    Order(Order),
    Home,
    Space,
    Duplicates,
    Stop,
}

/// What can be asked by name.
#[derive(Default)]
struct Names {
    places: Vec<(String, PathBuf)>,
    items: Vec<(PathBuf, bool)>,
}

/// The files shown, as [`crate::explorer::Explorer::said_key`] tells them apart.
type Key = (Option<PathBuf>, bool, usize);

enum Mic {
    Off,
    Starting,
    On,
    Ended(SpeechEnd),
    /// Windows hears no language the phrases are written in.
    NoLanguage,
}

/// The locale of the phrases and the recognizer's language: the interface's when Windows hears it,
/// else the first it hears.
fn language(spoken: &[String], locale: &str, written: &[String]) -> Option<(String, String)> {
    fn primary(tag: &str) -> &str {
        tag.split('-').next().unwrap_or(tag)
    }
    let hears = |locale: &str| {
        let exact = spoken.iter().find(|tag| tag.eq_ignore_ascii_case(locale));
        exact.or_else(|| {
            spoken
                .iter()
                .find(|tag| primary(tag).eq_ignore_ascii_case(primary(locale)))
        })
    };
    std::iter::once(locale)
        .chain(written.iter().map(String::as_str))
        .find_map(|locale| Some((locale.to_owned(), hears(locale)?.clone())))
}

const FOUND: [(TypeFilter, &str); 5] = [
    (TypeFilter::Image, "voice.type_image"),
    (TypeFilter::Document, "voice.type_document"),
    (TypeFilter::Video, "voice.type_video"),
    (TypeFilter::Audio, "voice.type_audio"),
    (TypeFilter::Archive, "voice.type_archive"),
];

/// The first `count` of the ways to say something.
fn commonest(ways: &str, count: usize) -> String {
    let ways: Vec<&str> = ways.split('|').take(count).collect();
    ways.join("|")
}

/// Everything that can be said in `locale`.
fn phrases(locale: &str, names: &Names) -> Phrases<Ask> {
    let ways = |key: &str| t!(key, locale = locale).into_owned();
    let mut all = Phrases::default();
    for (key, ask) in [
        ("voice.say_stop", Ask::Stop),
        ("voice.say_back", Ask::Order(Order::Back)),
        ("voice.say_forward", Ask::Order(Order::Forward)),
        ("voice.say_up", Ask::Order(Order::Up)),
        ("voice.say_home", Ask::Home),
        ("voice.say_all", Ask::Order(Order::SelectAll)),
        ("voice.say_none", Ask::Order(Order::SelectNone)),
        ("voice.say_look", Ask::Order(Order::Look)),
        ("voice.say_close_look", Ask::Order(Order::CloseLook)),
        ("voice.say_next", Ask::Order(Order::Next)),
        ("voice.say_previous", Ask::Order(Order::Previous)),
        ("voice.say_end_search", Ask::Order(Order::EndSearch)),
        ("voice.say_space", Ask::Space),
        ("voice.say_duplicates", Ask::Duplicates),
    ] {
        all.add(&ways(key), &ask);
    }
    let find = ways("voice.say_find");
    for (kind, key) in FOUND {
        for word in ways(key).split('|') {
            all.add_named(&find, word, &Ask::Order(Order::Find(kind)));
        }
    }
    let (open, show, select) = (
        ways("voice.say_open"),
        ways("voice.say_show"),
        ways("voice.say_select"),
    );
    for (label, path) in &names.places {
        all.add_named(&open, label, &Ask::Go(path.clone()));
    }
    // The commonest ways only: each is said for every item.
    let open = commonest(&open, 2);
    let (show, select) = (commonest(&show, 1), commonest(&select, 2));
    for (path, folder) in &names.items {
        let whole = arke_core::path::shown_name(path);
        let name = match whole.rsplit_once('.') {
            Some((name, _)) if !folder && !name.is_empty() => name,
            _ => whole.as_str(),
        };
        if *folder {
            all.add_named(&open, name, &Ask::Go(path.clone()));
        } else {
            all.add_named(&open, name, &Ask::Show(path.clone()));
            all.add_named(&show, name, &Ask::Show(path.clone()));
        }
        all.add_named(&select, name, &Ask::Select(path.clone()));
    }
    all
}

/// Some of what can be said, the first way of each.
fn examples(locale: &str, downloads: Option<&str>) -> Vec<String> {
    let first = |key: &str| {
        let ways = t!(key, locale = locale);
        ways.split('|').next().unwrap_or_default().to_owned()
    };
    let mut said = Vec::new();
    if let Some(name) = downloads {
        said.push(first("voice.say_open").replace('*', &name.to_lowercase()));
    }
    said.push(first("voice.say_find").replace('*', &first("voice.type_image")));
    said.extend(
        [
            "voice.say_look",
            "voice.say_next",
            "voice.say_all",
            "voice.say_back",
            "voice.say_stop",
        ]
        .map(first),
    );
    for one in &mut said {
        let mut letters = one.chars();
        if let Some(letter) = letters.next() {
            *one = letter.to_uppercase().chain(letters).collect();
        }
    }
    said
}

pub(super) struct Voice {
    focus: FocusHandle,
    orb: Entity<Orb>,
    /// Something is over the window: the orb rests.
    pub(super) covered: bool,
    shell: Arc<dyn Shell>,
    mic: Mic,
    /// The microphone, while it is open.
    listening: Option<Listening>,
    phrases: Phrases<Ask>,
    /// The locale the phrases are in, once known.
    locale: String,
    /// The Downloads folder's name, for an example.
    downloads: Option<String>,
    /// What was heard last, and whether it was done.
    last: Option<(String, bool)>,
    key: Option<Key>,
    _watch: Subscription,
}

impl EventEmitter<VoiceEvent> for Voice {}

impl Focusable for Voice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Voice {
    fn new(shell: Arc<dyn Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let orb = Orb::shared(cx);
        let watch = cx.observe(&orb, |this, _, cx| {
            if !this.covered {
                cx.notify();
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            orb,
            covered: false,
            shell,
            mic: Mic::Off,
            listening: None,
            phrases: Phrases::default(),
            locale: rust_i18n::locale().to_string(),
            downloads: None,
            last: None,
            key: None,
            _watch: watch,
        }
    }

    /// Opens the microphone for what `names` lets say.
    fn start(&mut self, names: Names, cx: &mut Context<Self>) {
        self.mic = Mic::Starting;
        self.last = None;
        cx.notify();
        let shell = Arc::clone(&self.shell);
        let asked = crate::ask::on_thread("speech-languages", move || shell.speech_languages());
        cx.spawn(async move |this, cx| {
            let heard = asked.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                // Stopped meanwhile.
                if !matches!(this.mic, Mic::Starting) || this.listening.is_some() {
                    return;
                }
                let written: Vec<String> = rust_i18n::available_locales!()
                    .into_iter()
                    .map(|locale| locale.to_string())
                    .collect();
                match language(&heard, &rust_i18n::locale(), &written) {
                    Some((locale, tag)) => this.listen(locale, tag, &names, cx),
                    None => this.mic = Mic::NoLanguage,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn listen(&mut self, locale: String, tag: String, names: &Names, cx: &mut Context<Self>) {
        self.phrases = phrases(&locale, names);
        self.locale = locale;
        let (tell, told) = flume::unbounded();
        let sink = Arc::new(move |heard| {
            let _ = tell.send(heard);
        });
        let all = self.phrases.all().to_vec();
        self.listening = Some(self.shell.listen(tag, all, sink));
        cx.spawn(async move |this, cx| {
            while let Ok(heard) = told.recv_async().await {
                if this.update(cx, |this, cx| this.heard(heard, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        // Said before it was stopped, and told after.
        if self.listening.is_none() {
            return;
        }
        match heard {
            Heard::Ready => self.mic = Mic::On,
            Heard::Said { text, sure } => {
                let ask = self.phrases.ask(&text).filter(|_| sure).cloned();
                self.last = Some((text, ask.is_some()));
                match ask {
                    Some(Ask::Stop) => self.stop(),
                    Some(ask) => cx.emit(VoiceEvent::Said(ask)),
                    None => {}
                }
            }
            Heard::Ended(why) => {
                self.listening = None;
                self.mic = Mic::Ended(why);
            }
        }
        cx.notify();
    }

    fn stop(&mut self) {
        self.listening = None;
        self.mic = Mic::Off;
    }

    /// The names of the files shown now can be said, not those of before.
    fn teach(&mut self, names: &Names) {
        let Some(listening) = &self.listening else {
            return;
        };
        let now = phrases(&self.locale, names);
        if now.all() != self.phrases.all() {
            listening.change(now.all().to_vec());
        }
        self.phrases = now;
    }

    /// The files shown are `key` now.
    fn follow(&mut self, key: Key, cx: &mut Context<Self>) {
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key.clone());
        if self.listening.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            let _ = this.update(cx, |this, cx| {
                if this.key.as_ref() == Some(&key) {
                    cx.emit(VoiceEvent::Rested);
                }
            });
        })
        .detach();
    }

    fn render_orb(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let settings = SettingsStore::global(cx).read(cx).settings.orb;
        let ball = theme::scaled_px(148.);
        let side = ball * ROOM;
        let look = orb::look(&settings);
        let (width, height) = (theme::scaled_px(WIDTH), theme::scaled_px(STAGE));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side on the screen"
        )]
        let sharp = |side: gpui::Pixels| (f32::from(side) * window.scale_factor()).round() as u32;
        let pixels = sharp(side);
        // Livelier while it listens.
        let speed = if matches!(self.mic, Mic::On) { 1.8 } else { 1. } * settings.pace.speed();
        let covered = self.covered;
        let picture = self.orb.update(cx, |orb, cx| {
            // The Studio's is larger, and is the one that shows.
            if !covered {
                orb.seen(look, pixels, speed, cx);
            }
            orb.picture.clone()
        });
        let scene = Drawing::Back(Backdrop {
            kind: settings.back.min(crate::settings::Orb::BACKS - 1),
            width: sharp(width),
            height: sharp(height),
            scale: window.scale_factor(),
            surface: look.surface,
            main: look.main,
            reflex: look.reflex,
            sample: false,
        });
        let behind = self.orb.update(cx, |orb, _| orb.still(Still::Voice, scene));
        let orb = self.orb.clone();
        div()
            .debug_selector(|| "voice-orb".to_owned())
            .relative()
            .w_full()
            .h(height)
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .children(behind.map(|image| img(image).absolute().inset_0().size_full()))
            .children(picture.map(|image| img(image).size(side).flex_none()))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx: &mut App| {
                            if phase != gpui::DispatchPhase::Capture || covered {
                                return;
                            }
                            let (middle, radius) = (bounds.center(), ball / 2.);
                            let hand = if bounds.contains(&e.position) {
                                Hand::At(
                                    (e.position.x - middle.x) / radius,
                                    (middle.y - e.position.y) / radius,
                                )
                            } else {
                                Hand::Gone
                            };
                            orb.read(cx).hand(hand);
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

impl Render for Voice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = t!("cmd.toggle_voice").into_owned();
        div()
            .id("voice-panel")
            .debug_selector(|| "voice-panel".to_owned())
            .a11y(gpui::Role::Group, title.clone())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &VoiceClose, _, cx| cx.emit(VoiceEvent::Closed)))
            .occlude()
            .w(theme::scaled_px(WIDTH))
            .flex()
            .flex_col()
            .rounded(theme::r_12())
            .border_1()
            .border_color(theme::line())
            .bg(theme::overlay())
            .shadow(theme::elev_menu())
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .p(theme::s_8())
                    .pl(theme::s_16())
                    .child(div().flex_1().font_weight(theme::FW_STRONG).child(title))
                    .child(
                        IconButton::new(
                            "voice-orb-design",
                            Icon::Orb,
                            t!("voice.orb").into_owned(),
                        )
                        .key_stop()
                        .on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| {
                                cx.emit(VoiceEvent::Design);
                            },
                        )),
                    )
                    .child(
                        IconButton::new(
                            "voice-close",
                            Icon::Close,
                            t!("studio.close").into_owned(),
                        )
                        .key_stop()
                        .on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| {
                                cx.emit(VoiceEvent::Closed);
                            },
                        )),
                    ),
            )
            .child(self.render_orb(window, cx))
            .child(self.render_state(cx))
    }
}

impl Voice {
    /// What it is doing, and what the user can do about it.
    fn said(&self) -> (String, String, Option<(&'static str, &'static str)>) {
        const MICROPHONE: &str = "ms-settings:privacy-microphone";
        const SPEECH: &str = "ms-settings:speech";
        let text = |key: &str| t!(key).into_owned();
        match &self.mic {
            Mic::Off => (text("voice.ready"), text("voice.ready_desc"), None),
            Mic::Starting => (text("voice.starting"), text("voice.ready_desc"), None),
            Mic::On => {
                let below = match &self.last {
                    None => text("voice.listening_desc"),
                    Some((said, true)) => format!("“{said}”"),
                    Some((said, false)) => t!("voice.unsure", said = said).into_owned(),
                };
                (text("voice.listening"), below, None)
            }
            Mic::Ended(SpeechEnd::Quiet) => (text("voice.quiet"), text("voice.quiet_desc"), None),
            Mic::Ended(SpeechEnd::Denied) => (
                text("voice.denied"),
                text("voice.denied_desc"),
                Some(("voice.open_settings", MICROPHONE)),
            ),
            Mic::Ended(SpeechEnd::NoMicrophone) => (
                text("voice.no_mic"),
                text("voice.no_mic_desc"),
                Some(("voice.open_settings", "ms-settings:sound")),
            ),
            Mic::Ended(SpeechEnd::Failed(why)) => (text("voice.failed"), why.clone(), None),
            Mic::NoLanguage => (
                text("voice.no_language"),
                text("voice.no_language_desc"),
                Some(("voice.open_settings", SPEECH)),
            ),
        }
    }

    fn render_state(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (title, below, settings) = self.said();
        let on = matches!(self.mic, Mic::Starting | Mic::On);
        let asks = examples(&self.locale, self.downloads.as_deref());
        let press = Button::new(
            "voice-start",
            if on {
                t!("voice.stop").into_owned()
            } else {
                t!("voice.start").into_owned()
            },
        )
        .icon(if on { Icon::Close } else { Icon::Mic })
        .variant(if on {
            ButtonVariant::Subtle
        } else {
            ButtonVariant::Primary
        })
        .key_stop()
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if on {
                this.stop();
                cx.notify();
            } else {
                cx.emit(VoiceEvent::Start);
            }
        }));
        div()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .p(theme::s_16())
            .child(
                div()
                    .id("voice-state")
                    .a11y_live(gpui::Role::Status, format!("{title}. {below}"))
                    .flex()
                    .flex_col()
                    .gap(theme::s_4())
                    .text_center()
                    .child(div().font_weight(theme::FW_STRONG).child(title))
                    .child(
                        div()
                            .text_size(theme::fs_13())
                            .text_color(theme::text_muted())
                            .child(below),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(theme::s_8())
                    .child(press)
                    .children(settings.map(|(label, page)| {
                        Button::new("voice-settings", t!(label).into_owned())
                            .key_stop()
                            .on_click(move |_, _, cx| super::update_page::open_url(page, cx))
                    })),
            )
            .child(theme::type_panel_label(div()).child(t!("voice.can_say").into_owned()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme::s_6())
                    .children(asks.into_iter().map(|ask| {
                        div()
                            .px(theme::s_8())
                            .py(theme::s_4())
                            .rounded(theme::R_FULL)
                            .bg(theme::wash())
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(ask)
                    })),
            )
    }
}

impl Workspace {
    pub(super) fn toggle_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.voice.is_some() {
            self.close_voice(window, cx);
            return;
        }
        let shell = Arc::clone(&self.services.shell);
        let voice = cx.new(|cx| Voice::new(shell, window, cx));
        let downloads = self
            .active_view()
            .read(cx)
            .places()
            .iter()
            .find(|place| place.kind == PlaceKind::Folder(KnownFolder::Downloads))
            .map(|place| place.label.clone());
        voice.update(cx, |voice, _| voice.downloads = downloads);
        let events = cx.subscribe_in(
            &voice,
            window,
            |this, voice, event, window, cx| match event {
                VoiceEvent::Closed => this.close_voice(window, cx),
                VoiceEvent::Design => this.open_studio(StudioTab::Orb, window, cx),
                VoiceEvent::Start => {
                    let names = this.names_said(cx);
                    voice.update(cx, |voice, cx| voice.start(names, cx));
                }
                VoiceEvent::Rested => {
                    let names = this.names_said(cx);
                    voice.update(cx, |voice, _| voice.teach(&names));
                }
                VoiceEvent::Said(ask) => this.do_said(ask, window, cx),
            },
        );
        self.voice = Some((voice, events));
        cx.notify();
    }

    /// The places of the sidebar and the files shown.
    fn names_said(&self, cx: &App) -> Names {
        let explorer = self.active_view().read(cx);
        let mut places: Vec<_> = explorer
            .places()
            .iter()
            .map(|place| (place.label.clone(), place.path.clone()))
            .collect();
        places.push((t!("space.user_folder").into_owned(), super::home()));
        Names {
            places,
            items: explorer.said_items(),
        }
    }

    fn do_said(&mut self, ask: &Ask, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.active_view().clone();
        match ask {
            Ask::Go(path) => {
                let path = path.clone();
                if self.active_pinned_elsewhere(&path, cx) {
                    self.open_tab(path, self.end_of_tabs(), true, window, cx);
                } else {
                    self.clear_pages_here();
                    view.update(cx, |e, cx| e.navigate(path, arke_core::NavKind::New, cx));
                }
            }
            Ask::Show(path) => {
                view.update(cx, |e, cx| e.show_said(path, true, cx));
            }
            Ask::Select(path) => {
                view.update(cx, |e, cx| e.show_said(path, false, cx));
            }
            Ask::Order(order) => view.update(cx, |e, cx| e.obey(*order, window, cx)),
            Ask::Home => self.open_home(false, window, cx),
            Ask::Space => self.open_space(window, cx),
            Ask::Duplicates => self.find_duplicates(window, cx),
            Ask::Stop => {}
        }
        cx.notify();
    }

    fn close_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.voice = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// The panel over the bottom right corner of the files, which go on working under it.
    pub(super) fn render_voice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (voice, _) = self.voice.as_ref()?;
        let covered = self.covered();
        if voice.read(cx).covered != covered {
            voice.update(cx, |voice, _| voice.covered = covered);
        }
        let key = self.active_view().read(cx).said_key();
        if voice.read(cx).key.as_ref() != Some(&key) {
            voice.update(cx, |voice, cx| voice.follow(key, cx));
        }
        Some(
            div()
                .absolute()
                .right(theme::s_16())
                .bottom(theme::scaled_px(48.))
                .child(voice.clone())
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_the_interfaces_or_one_windows_hears() {
        let written = ["en", "es", "pt-BR"].map(str::to_owned);
        let pick = |heard: &[&str], locale| {
            let heard: Vec<String> = heard.iter().map(|tag| (*tag).to_owned()).collect();
            language(&heard, locale, &written)
        };
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(pick(&["en-US", "es-MX"], "es"), pair("es", "es-MX"));
        // The interface in English, and Windows hears Spanish only: the phrases are in Spanish.
        assert_eq!(pick(&["es-MX"], "en"), pair("es", "es-MX"));
        assert_eq!(pick(&["pt-PT", "pt-BR"], "pt-BR"), pair("pt-BR", "pt-BR"));
        assert_eq!(pick(&["xx-YY"], "en"), None);
        assert_eq!(pick(&[], "en"), None);
    }

    /// Each language has words for everything, none of which means two things.
    #[test]
    fn every_language_can_ask_everything() {
        let names = Names {
            places: vec![("Descargas".into(), "C:/d".into())],
            items: vec![
                ("C:/x/Viajes_2026".into(), true),
                ("C:/x/factura-julio.pdf".into(), false),
            ],
        };
        for locale in rust_i18n::available_locales!() {
            let all = phrases(&locale, &names);
            let asked: std::collections::HashSet<_> =
                all.all().iter().filter_map(|said| all.ask(said)).collect();
            // 14 plain ones, 5 types, 2 folders to go to and 1 to select, a file to show and select.
            assert_eq!(asked.len(), 14 + 5 + 3 + 2, "{locale}");
            for example in examples(&locale, Some("Descargas")) {
                assert!(all.ask(&example).is_some(), "{locale}: {example}");
            }
        }
    }
}
