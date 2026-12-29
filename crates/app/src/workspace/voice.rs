// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The voice panel, as `BuzzAgent`'s: the orb, alive, and under it what is going on. There is no
//! voice model yet: the panel says so, shows what it will be asked, and its button waits. It
//! listens to nothing.

use arke_platform::orb::ROOM;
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
use crate::orb::{Hand, Orb};
use crate::settings::SettingsStore;
use crate::theme;

actions!(voice, [VoiceClose]);

const CONTEXT: &str = "Voice";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", VoiceClose, Some(CONTEXT))]);
}

pub(super) type Shown = (Entity<Voice>, Subscription);

pub(super) enum VoiceEvent {
    Closed,
    /// The Studio's tab of the orb was asked for.
    Design,
}

pub(super) struct Voice {
    focus: FocusHandle,
    orb: Entity<Orb>,
    /// Something is over the window: the orb rests.
    pub(super) covered: bool,
    _watch: Subscription,
}

impl EventEmitter<VoiceEvent> for Voice {}

impl Focusable for Voice {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Voice {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            _watch: watch,
        }
    }

    fn render_orb(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let settings = SettingsStore::global(cx).read(cx).settings.orb;
        let ball = theme::scaled_px(148.);
        let side = ball * ROOM;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side on the screen"
        )]
        let pixels = (f32::from(side) * window.scale_factor()).round() as u32;
        let covered = self.covered;
        let picture = self.orb.update(cx, |orb, cx| {
            // The Studio's is larger, and is the one that shows.
            if !covered {
                orb.seen(orb::look(&settings), pixels, settings.pace.speed(), cx);
            }
            orb.picture.clone()
        });
        let orb = self.orb.clone();
        div()
            .debug_selector(|| "voice-orb".to_owned())
            .relative()
            .w_full()
            .h(ball * 1.3)
            .flex()
            .items_center()
            .justify_center()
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
            .w(theme::scaled_px(320.))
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
            .child(state())
    }
}

/// What it is doing, what it can be asked, and the button that starts it.
fn state() -> gpui::Div {
    let asks = [
        t!("voice.ask_open"),
        t!("voice.ask_find"),
        t!("voice.ask_select"),
        t!("voice.ask_move"),
    ];

    div()
        .flex()
        .flex_col()
        .gap(theme::s_12())
        .p(theme::s_16())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .text_center()
                .child(
                    div()
                        .font_weight(theme::FW_STRONG)
                        .child(t!("voice.none").into_owned()),
                )
                .child(
                    div()
                        .text_size(theme::fs_13())
                        .text_color(theme::text_muted())
                        .child(t!("voice.none_desc").into_owned()),
                ),
        )
        .child(theme::type_panel_label(div()).child(t!("voice.soon").into_owned()))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme::s_6())
                .children(asks.map(|ask| {
                    div()
                        .px(theme::s_8())
                        .py(theme::s_4())
                        .rounded(theme::R_FULL)
                        .bg(theme::wash())
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(ask.into_owned())
                })),
        )
        .child(
            div().flex().justify_center().child(
                Button::new("voice-start", t!("voice.start").into_owned())
                    .icon(Icon::Mic)
                    .variant(ButtonVariant::Primary)
                    .disabled(true),
            ),
        )
}

impl Workspace {
    pub(super) fn toggle_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.voice.is_some() {
            self.close_voice(window, cx);
            return;
        }
        let voice = cx.new(|cx| Voice::new(window, cx));
        let events = cx.subscribe_in(&voice, window, |this, _, event, window, cx| match event {
            VoiceEvent::Closed => this.close_voice(window, cx),
            VoiceEvent::Design => this.open_studio(StudioTab::Orb, window, cx),
        });
        self.voice = Some((voice, events));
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
