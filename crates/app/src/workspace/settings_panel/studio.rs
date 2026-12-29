// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Studio ("Diseño Estudio"), as `BuzzAgent`'s: a dialog over the window with what is being
//! changed on its left, alive, and its choices on the right. The palette, the logo, Boberto,
//! the wheel of a drag (`studio/wheel.rs`), the orb (`studio/orb.rs`) and the pointer
//! (`studio/cursor.rs`) have a tab each. Everything is kept as it is picked; "Reset" goes back to
//! how it was when the Studio was opened.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Instant;

use arke_boberto::Item;
use arke_ui::components::logo;
use gpui::{
    AnyElement, App, Background, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, Pixels, Point, Render, ScrollHandle, SharedString, Size, Subscription, Window,
    actions, canvas, div, img, linear_color_stop, linear_gradient, prelude::*, px, size, svg,
};
use serde_json::json;

use super::rows::set;
use super::tiles::{OnPick, mode_tiles, palette_tile, pick, radio_group, radio_group_with};
use super::{appearance, tiles::THEME_TILE};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::boberto::{Art, Boberto};
use crate::brand;
use crate::components::{
    Button, ButtonVariant, Checkbox, Dialog, IconButton, swatch_dot, swatch_ring,
};
use crate::keynav::KeyStop as _;
use crate::redraw::Stores;
use crate::settings::{
    Accent, LogoColor, LogoEyes, LogoMotion, LogoShape, Settings, SettingsStore, ThemeMode,
};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::workspace::companion::{self, Logo, Spot};

mod cursor;
pub(in crate::workspace) mod orb;
mod wheel;

actions!(studio, [StudioClose]);

const CONTEXT: &str = "Studio";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", StudioClose, Some(CONTEXT))]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StudioTab {
    Palette,
    Logo,
    Boberto,
    Wheel,
    Orb,
    Cursor,
}

const TABS: [StudioTab; 6] = [
    StudioTab::Palette,
    StudioTab::Logo,
    StudioTab::Boberto,
    StudioTab::Wheel,
    StudioTab::Orb,
    StudioTab::Cursor,
];

/// What of Boberto is being chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Gestures,
    Looks,
    Visor,
    Accessory,
    Scene,
    Interaction,
    Borders,
}

const PARTS: [Part; 7] = [
    Part::Gestures,
    Part::Looks,
    Part::Visor,
    Part::Accessory,
    Part::Scene,
    Part::Interaction,
    Part::Borders,
];

/// A color the user can make instead of picking one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Free {
    Accent,
    Head,
    Ink,
    Mask,
    Mouth,
    Skin,
    Glass,
    Wheel,
    OrbMain,
    OrbReflex,
    OrbBody,
    Cursor,
}

type Name = Cow<'static, str>;

/// One option of a choice.
struct Choice {
    name: String,
    /// Its tooltip, if it says more than the name.
    help: String,
    picked: bool,
    face: Shown,
    pick: OnPick,
}

/// How an option is shown.
enum Shown {
    /// A sign over its name.
    Sign(String),
    /// A picture over its name, `0` high.
    Picture(f32, AnyElement),
    /// A picture alone; its name is the tooltip.
    Bare(AnyElement),
    /// A round color, with a letter on it.
    Color(Background, Option<Icon>),
    /// A tab: a sign over its name, raised while it is the open one.
    Tab(Icon),
    /// A tab of a tab: its name, underlined while it is the open one.
    Under,
    /// Its name over a line about it.
    Words,
    /// Its name in a line, after what is before it.
    Chip(Option<AnyElement>),
}

/// How the Studio was when it was opened.
struct Before {
    settings: Box<Settings>,
    boberto: BTreeMap<String, String>,
}

pub(crate) enum StudioEvent {
    Closed,
}

pub(crate) struct Studio {
    tab: StudioTab,
    part: Part,
    options: Entity<Options>,
    /// What changed was only his picture.
    only_stage: bool,
    changes: u64,
    /// Which list of Boberto's looks and of his accessory is open.
    looks: usize,
    accessory: usize,
    focus: FocusHandle,
    groups: RefCell<HashMap<&'static str, FocusHandle>>,
    scroll: ScrollHandle,
    bar: crate::scrollbar::ScrollbarDrag,
    logo: Entity<Logo>,
    boberto: Entity<Boberto>,
    /// The wheel on the stage.
    demo: Rc<RefCell<crate::explorer::wheel::Demo>>,
    orb: Entity<crate::orb::Orb>,
    cursors: RefCell<cursor::Pictures>,
    /// The state of the pointer its stage shows.
    cursor_kind: crate::cursor::Kind,
    orbs: RefCell<orb::History>,
    /// The orb is held, to be turned.
    held: Rc<Cell<Option<orb::Held>>>,
    /// The changes of the orb's stills the options were drawn with.
    orb_changes: u64,
    /// The border under the pointer, shown instead of the chosen one.
    tried: Option<String>,
    free: Option<Free>,
    code: Entity<TextInput>,
    sliding: Rc<Cell<bool>>,
    before: Before,
    leaving: bool,
    /// How many times a button at the bottom went back, and to what: read out.
    went_back: (usize, String),
    stage: Rc<Cell<Size<Pixels>>>,
    /// The size Boberto was last told to have here.
    told: Option<f32>,
    inside: Rc<Cell<bool>>,
    corner: Rc<Cell<Point<Pixels>>>,
    since: Instant,
    _watch: Vec<Subscription>,
}

impl EventEmitter<StudioEvent> for Studio {}

impl Focusable for Studio {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn settings(cx: &App) -> Settings {
    SettingsStore::try_global(cx).map_or_else(Settings::default, |s| s.read(cx).settings.clone())
}

/// Has the engine do `method`.
fn engine(boberto: &Entity<Boberto>, method: &'static str, args: serde_json::Value) -> OnPick {
    let boberto = boberto.clone();
    Rc::new(move |cx: &mut App| boberto.read(cx).call(method, args.clone()))
}

fn setting(apply: impl Fn(&mut Settings) + 'static) -> OnPick {
    let apply = Rc::new(apply);
    Rc::new(move |cx: &mut App| {
        let apply = Rc::clone(&apply);
        set(cx, move |st| apply(st));
    })
}

/// `#rrggbb` as the theme draws it.
fn color(hex: &str) -> gpui::Rgba {
    theme::fixed(Accent::parse_hex(hex).unwrap_or(0))
}

/// The two halves of "automatic".
fn half_and_half() -> Background {
    linear_gradient(
        135.,
        linear_color_stop(theme::fixed(0xf4_f4f5), 0.49),
        linear_color_stop(theme::fixed(0x0e_1015), 0.51),
    )
}

fn part_name(part: Part) -> Name {
    match part {
        Part::Gestures => t!("studio.gestures"),
        Part::Looks => t!("settings.appearance"),
        Part::Visor => t!("studio.visor"),
        Part::Accessory => t!("settings.boberto_outfit"),
        Part::Scene => t!("studio.scene"),
        Part::Interaction => t!("studio.interaction"),
        Part::Borders => t!("studio.borders"),
    }
}

const fn part_icon(part: Part) -> Icon {
    match part {
        Part::Gestures => Icon::Gesture,
        Part::Looks => Icon::KfUser,
        Part::Visor => Icon::Visor,
        Part::Accessory => Icon::Hat,
        Part::Scene => Icon::Image,
        Part::Interaction => Icon::Pointer,
        Part::Borders => Icon::Frame,
    }
}

/// The track a row of tabs is in.
fn track() -> gpui::Div {
    div()
        .p(theme::s_4())
        .rounded(theme::r_12())
        .border_1()
        .border_color(theme::line())
        .bg(theme::segment_track())
}

/// `el` as a tab in a [`track`]: raised while it is the open one.
fn tab_look(el: gpui::Stateful<gpui::Div>, on: bool) -> gpui::Stateful<gpui::Div> {
    let el = el
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::r_8())
        .font_weight(theme::FW_STRONG);
    if on {
        el.bg(theme::segment_thumb_on_overlay())
            .shadow(theme::elev_thumb())
            .text_color(theme::text())
    } else {
        el.text_color(theme::text_muted())
            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
    }
}

fn tab_icon(icon: Icon, side: Pixels, on: bool) -> gpui::Svg {
    svg()
        .path(icon.path())
        .flex_none()
        .size(side)
        .text_color(if on {
            theme::signal()
        } else {
            theme::text_muted()
        })
}

fn heading(text: Name) -> AnyElement {
    theme::type_panel_label(div())
        .pt(theme::s_4())
        .child(text.into_owned())
        .into_any_element()
}

fn note(text: Name) -> AnyElement {
    div()
        .text_size(theme::fs_13())
        .text_color(theme::text_muted())
        .child(text.into_owned())
        .into_any_element()
}

fn rule() -> AnyElement {
    div()
        .w_full()
        .h(px(1.))
        .flex_none()
        .bg(theme::line())
        .into_any_element()
}

impl Studio {
    pub(crate) fn new(tab: StudioTab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let boberto = Boberto::shared(cx);
        let code = cx.new(|cx| TextInput::new("#RRGGBB", cx).key_stop());
        let mut watch = crate::redraw::follow(Stores::SETTINGS, cx);
        watch.push(cx.observe(&boberto, |this, boberto, cx| {
            // A new picture of him is for the stage alone.
            let changes = boberto.read(cx).changes;
            let same = std::mem::replace(&mut this.changes, changes) == changes;
            if this.tab == StudioTab::Boberto {
                this.only_stage |= same;
                cx.notify();
            }
        }));
        let orb = crate::orb::Orb::shared(cx);
        watch.push(cx.observe(&orb, |this, orb, cx| {
            let changes = orb.read(cx).changes;
            let same = std::mem::replace(&mut this.orb_changes, changes) == changes;
            if this.tab == StudioTab::Orb {
                this.only_stage |= same;
                cx.notify();
            }
        }));
        let options = {
            let studio = cx.entity().downgrade();
            cx.new(|_| Options { studio })
        };
        watch.push(cx.observe_self(|this, cx| {
            if !std::mem::take(&mut this.only_stage) {
                this.options.update(cx, |_, cx| cx.notify());
            }
        }));
        watch.push(cx.subscribe_in(&code, window, Self::on_code));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            tab,
            part: Part::Gestures,
            options,
            only_stage: false,
            changes: 0,
            looks: 0,
            accessory: 0,
            focus,
            groups: RefCell::default(),
            scroll: ScrollHandle::new(),
            bar: crate::scrollbar::ScrollbarDrag::default(),
            logo: cx.new(|cx| Logo::new(330., cx)),
            before: Before {
                settings: Box::new(settings(cx)),
                boberto: boberto.read(cx).choices(),
            },
            boberto,
            demo: Rc::default(),
            orb,
            cursors: RefCell::default(),
            cursor_kind: crate::cursor::Kind::Normal,
            orbs: Self::orb_history(settings(cx).orb),
            held: Rc::default(),
            orb_changes: 0,
            tried: None,
            free: None,
            code,
            sliding: Rc::default(),
            leaving: false,
            went_back: (0, String::new()),
            stage: Rc::default(),
            told: None,
            inside: Rc::default(),
            corner: Rc::default(),
            since: Instant::now(),
            _watch: watch,
        }
    }

    pub(crate) fn show(&mut self, tab: StudioTab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.turned();
            cx.notify();
        }
    }

    /// Another list is on the right.
    fn turned(&mut self) {
        self.free = None;
        self.tried = None;
        self.scroll.set_offset(Point::default());
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if !self.leaving {
            self.leaving = true;
            self.give_back(cx);
            cx.emit(StudioEvent::Closed);
        }
    }

    /// Only what is on the stage changed.
    fn redraw_stage(&mut self, cx: &mut Context<Self>) {
        self.only_stage = true;
        cx.notify();
    }

    /// Boberto goes back to the sidebar.
    fn give_back(&mut self, cx: &mut Context<Self>) {
        if self.told.take().is_some() {
            self.boberto.update(cx, |b, cx| {
                b.stage(None);
                cx.notify();
            });
        }
    }

    /// Has it read out that a button went back to `what`.
    fn said_back(&mut self, what: String, cx: &mut Context<Self>) {
        self.went_back = (self.went_back.0 + 1, what);
        cx.notify();
    }

    /// "Reset" and "As new": what the open tab chooses as it is in `to`.
    fn go_back(&self, to: &Settings, boberto: BTreeMap<String, String>, cx: &mut Context<Self>) {
        let to = to.clone();
        match self.tab {
            StudioTab::Palette => set(cx, |st| {
                st.theme = to.theme;
                st.dark_shade = to.dark_shade;
                st.light_shade = to.light_shade;
                st.accent = to.accent;
            }),
            StudioTab::Logo => set(cx, |st| st.copy_logo(&to)),
            StudioTab::Boberto => self.boberto.read(cx).restart(boberto),
            StudioTab::Wheel => set(cx, |st| {
                (st.wheel_skin, st.wheel_color) = (to.wheel_skin, to.wheel_color);
                st.drag_wheel = to.drag_wheel;
            }),
            StudioTab::Orb => set(cx, |st| st.orb = to.orb),
            StudioTab::Cursor => set(cx, |st| st.pointer = to.pointer),
        }
    }

    // -- Choices -----------------------------------------------------------------------------------

    fn focus_of(&self, id: &'static str, cx: &App) -> FocusHandle {
        self.groups
            .borrow_mut()
            .entry(id)
            .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true))
            .clone()
    }

    /// Options of which one is picked, `columns` in each row (0: as many as fit).
    fn choose(
        &self,
        id: &'static str,
        label: Name,
        columns: u16,
        options: Vec<Choice>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        self.group(id, label, columns, options, window, cx)
            .into_any_element()
    }

    fn group(
        &self,
        id: &'static str,
        label: Name,
        columns: u16,
        options: Vec<Choice>,
        window: &Window,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let focus = self.focus_of(id, cx);
        let focused = focus.is_focused(window);
        let keys = focused && window.last_input_was_keyboard();
        let at = options.iter().position(|o| o.picked);
        let picks = options.iter().map(|o| Rc::clone(&o.pick)).collect();
        let tiles = options
            .into_iter()
            .enumerate()
            .map(|(ix, option)| {
                let picked = option.picked;
                option_tile((id, ix), option, gpui::Role::RadioButton)
                    .when(
                        focused && picked,
                        gpui::StatefulInteractiveElement::aria_active_descendant,
                    )
                    .when(keys && picked, |d| d.shadow(theme::focus_ring()))
                    .into_any_element()
            })
            .collect();
        radio_group_with(id, label, &focus, picks, at, tiles)
            .when(columns > 0, |d| d.grid().grid_cols(columns))
    }

    /// Options that each do something of their own, or are turned on and off.
    fn buttons(id: &'static str, columns: u16, toggles: bool, options: Vec<Choice>) -> AnyElement {
        let role = if toggles {
            gpui::Role::CheckBox
        } else {
            gpui::Role::Button
        };
        div()
            .grid()
            .grid_cols(columns)
            .gap(theme::s_8())
            .children(
                options
                    .into_iter()
                    .enumerate()
                    .map(|(ix, option)| option_tile((id, ix), option, role).key_stop()),
            )
            .into_any_element()
    }

    /// A choice among the engine's `items`, `now` picked, each set with `method`.
    fn items(
        &self,
        items: &[Item],
        now: &str,
        method: &'static str,
        face: impl Fn(&Item) -> Shown,
    ) -> Vec<Choice> {
        items
            .iter()
            .map(|item| Choice {
                name: item.name.clone(),
                help: item.help.clone(),
                picked: item.id.eq_ignore_ascii_case(now),
                face: face(item),
                pick: engine(&self.boberto, method, json!([item.id])),
            })
            .collect()
    }

    /// The engine's colors as swatches; "automatic" in two halves.
    fn colors(&self, items: &[Item], now: &str, method: &'static str) -> Vec<Choice> {
        self.items(items, now, method, |item| {
            let hex = if item.color.starts_with('#') {
                &item.color
            } else {
                &item.id
            };
            if hex.starts_with('#') {
                Shown::Color(color(hex).into(), None)
            } else {
                Shown::Color(half_and_half(), None)
            }
        })
    }

    /// The "+" after a row of swatches, for a color of one's own; ringed while that is the
    /// chosen one.
    fn plus(&self, free: Free, picked: bool, cx: &mut Context<Self>) -> AnyElement {
        let open = self.free == Some(free);
        let dot = div()
            .id(("studio-plus", free as usize))
            .debug_selector(move || format!("studio-plus-{free:?}"))
            .size(dot_size())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::R_FULL)
            .border_1()
            .border_color(theme::line_strong())
            .bg(if open {
                theme::wash_strong()
            } else {
                theme::wash()
            })
            .cursor_pointer()
            .child(
                svg()
                    .path(Icon::Plus.path())
                    .size(theme::s_12())
                    .text_color(theme::text()),
            )
            .a11y_button(t!("settings.custom").into_owned())
            .key_stop()
            .tooltip(crate::workspace::tooltip(
                t!("settings.custom").into_owned(),
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.free = (this.free != Some(free)).then_some(free);
                let now = Accent::hex(this.now(free, cx));
                this.code.update(cx, |input, cx| input.set_text(now, cx));
                cx.notify();
            }));
        swatch_ring(picked, dot.into_any_element()).into_any_element()
    }

    /// The square of colors and the code under a row whose "+" is open.
    fn mixer(&self, free: Free, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        if self.free != Some(free) {
            return None;
        }
        let this = cx.entity().downgrade();
        let color = self.now(free, cx);
        let name = format!("studio-color-{free:?}");
        let colors = crate::components::ColorPicker::new(name, color, move |c, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.mixed(c, cx);
                this.code
                    .update(cx, |input, cx| input.set_text(Accent::hex(c), cx));
            });
        });
        let code = crate::components::field(&self.code, window, cx)
            .debug_selector(|| "studio-code".to_owned())
            .w(theme::width_for_text(96.))
            .h(theme::h_ctl_sm())
            .text_size(theme::fs_12());
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap(theme::s_12())
                .child(colors)
                .child(code)
                .into_any_element(),
        )
    }

    /// The color `free` is of has now.
    fn now(&self, free: Free, cx: &App) -> u32 {
        let s = settings(cx);
        let accent = appearance::accent_drawn(s.accent);
        let of = |color: LogoColor| match color {
            LogoColor::Color(color) => color,
            LogoColor::Auto | LogoColor::Accent => accent,
        };
        let state = &self.boberto.read(cx).state;
        match free {
            Free::Accent => accent,
            Free::Head => of(s.logo_head),
            Free::Ink => of(s.logo_ink),
            Free::Mask => of(s.logo_mask_color),
            Free::Mouth => of(s.logo_mouth_color),
            Free::Skin => Accent::parse_hex(&state.skin_color).unwrap_or(accent),
            Free::Glass => Accent::parse_hex(&state.visor_color).unwrap_or(accent),
            Free::Wheel => of(s.wheel_color),
            Free::OrbMain => orb::tones(&s.orb).0,
            Free::OrbReflex => orb::tones(&s.orb).1,
            Free::OrbBody => of(s.orb.body),
            Free::Cursor => of(s.pointer.color),
        }
    }

    fn on_code(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *event == InputEvent::Cancel {
            self.free = None;
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        let text = input.read(cx).committed_text();
        // While typing only six digits: the third would be a color of its own otherwise.
        let whole = text.trim().trim_start_matches('#').len() == 6;
        if (whole || *event == InputEvent::Confirm)
            && let Some(color) = Accent::parse_hex(&text)
        {
            self.mixed(color, cx);
        }
    }

    /// A color of the user's own for what the open "+" is of.
    fn mixed(&self, color: u32, cx: &mut Context<Self>) {
        let own = LogoColor::Color(color);
        let hex = Accent::hex(color).to_ascii_lowercase();
        match self.free {
            Some(Free::Accent) => set(cx, |st| st.accent = Accent::Color(color)),
            Some(Free::Head) => set(cx, |st| st.logo_head = own),
            Some(Free::Ink) => set(cx, |st| st.logo_ink = own),
            Some(Free::Mask) => set(cx, |st| {
                st.logo_mask_color = own;
                st.logo_mask = Some(true);
            }),
            Some(Free::Mouth) => set(cx, |st| {
                st.logo_mouth_color = own;
                st.logo_mouth = Some(true);
            }),
            Some(Free::Wheel) => set(cx, |st| st.wheel_color = own),
            Some(Free::OrbMain) => {
                set(cx, |st| orb::with_tone(&mut st.orb, Some(own), None));
            }
            Some(Free::OrbReflex) => {
                set(cx, |st| orb::with_tone(&mut st.orb, None, Some(own)));
            }
            Some(Free::Cursor) => set(cx, |st| cursor::color(st, own)),
            Some(Free::OrbBody) => set(cx, |st| st.orb.body = own),
            Some(Free::Skin) => self.boberto.read(cx).call("setSkinColor", json!([hex])),
            Some(Free::Glass) => {
                self.boberto
                    .read(cx)
                    .call("setVisor", json!([{ "color": hex }]));
            }
            None => {}
        }
    }

    // -- The palette -------------------------------------------------------------------------------

    fn palette(&self, s: &Settings, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let held = |id: &'static str| {
            let focus = self.focus_of(id, cx);
            let focused = focus.is_focused(window);
            (
                focus,
                (focused, focused && window.last_input_was_keyboard()),
            )
        };
        let (mode_focus, mode_held) = held("studio-mode");
        let dark = self.palettes(
            "studio-dark",
            t!("studio.dark_themes"),
            &appearance::dark_style_options(),
            (s.theme != ThemeMode::Light).then_some(s.dark_shade),
            |shade| crate::workspace::look::dark_style(shade).look(),
            |st, shade| {
                st.dark_shade = shade;
                if st.theme == ThemeMode::Light {
                    st.theme = ThemeMode::Dark;
                }
            },
            window,
            cx,
        );
        let light = self.palettes(
            "studio-light",
            t!("studio.light_themes"),
            &appearance::light_style_options(),
            (s.theme != ThemeMode::Dark).then_some(s.light_shade),
            |shade| crate::workspace::look::light_style(shade).look(),
            |st, shade| {
                st.light_shade = shade;
                if st.theme == ThemeMode::Dark {
                    st.theme = ThemeMode::Light;
                }
            },
            window,
            cx,
        );
        let mut accents = vec![Choice {
            name: t!("accent.arke").into_owned(),
            help: String::new(),
            picked: s.accent == Accent::Arke,
            face: Shown::Color(theme::accent_default().into(), None),
            pick: setting(|st| st.accent = Accent::Arke),
        }];
        accents.extend(theme::ACCENT_PRESETS.iter().map(|&(name, color)| Choice {
            name: appearance::accent_name(name).into_owned(),
            help: String::new(),
            picked: s.accent == Accent::Color(color),
            face: Shown::Color(theme::accent_preview(color).into(), None),
            pick: setting(move |st| st.accent = Accent::Color(color)),
        }));
        if let Some(system) = crate::platform::sys::system_accent() {
            accents.push(Choice {
                name: t!("settings.accent_windows").into_owned(),
                help: String::new(),
                picked: s.accent == Accent::Windows,
                face: Shown::Color(theme::accent_preview(system).into(), Some(Icon::LetterW)),
                pick: setting(|st| st.accent = Accent::Windows),
            });
        }
        let own = appearance::custom_accent(s.accent);
        let accents = self.row_of_colors(
            "studio-accent",
            t!("settings.accent"),
            accents,
            Some((Free::Accent, own)),
            window,
            cx,
        );
        vec![
            theme::type_page_section(div())
                .child(t!("studio.palette").into_owned())
                .into_any_element(),
            note(t!("studio.palette_desc")),
            mode_tiles(s, &mode_focus, mode_held, THEME_TILE),
            rule(),
            accents,
            rule(),
            dark,
            light,
        ]
    }

    #[expect(clippy::too_many_arguments, reason = "one list, two callers")]
    fn palettes<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        title: Name,
        options: &[(T, Name)],
        current: Option<T>,
        look: impl Fn(T) -> theme::PaletteLook,
        apply: fn(&mut Settings, T),
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let focus = self.focus_of(id, cx);
        let focused = focus.is_focused(window);
        let held = (focused, focused && window.last_input_was_keyboard());
        let at = options.iter().position(|(v, _)| Some(*v) == current);
        let mut picks = Vec::new();
        let tiles = options
            .iter()
            .enumerate()
            .map(|(ix, &(value, ref name))| {
                let picked = at == Some(ix);
                let pick = pick(move |st| apply(st, value), held, picked);
                picks.push(Rc::clone(&pick.0));
                palette_tile((id, ix), name.to_string(), picked, look(value), &pick)
            })
            .collect();
        let count = options.len();
        div()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(
                div()
                    .flex()
                    .gap(theme::s_8())
                    .child(theme::type_panel_label(div()).child(title.clone().into_owned()))
                    .child(theme::type_caption(div()).child(count.to_string())),
            )
            .child(radio_group(id, title, &focus, picks, at, tiles).gap(theme::s_12()))
            .into_any_element()
    }

    /// A named row of colors, with "+" for one more; its hues under it while that is open.
    fn row_of_colors(
        &self,
        id: &'static str,
        name: Name,
        options: Vec<Choice>,
        free: Option<(Free, bool)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mixer = free.and_then(|(free, _)| self.mixer(free, window, cx));
        let plus = free.map(|(free, picked)| self.plus(free, picked, cx));
        // In the same flow as the colors, so it isn't left alone in a line under them.
        let dots = self
            .group(id, name.clone(), 0, options, window, cx)
            .gap(theme::s_4())
            .children(plus);
        div()
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .w(theme::width_for_text(118.))
                            .flex_none()
                            .text_size(theme::fs_13())
                            .font_weight(theme::FW_STRONG)
                            .child(name.into_owned()),
                    )
                    .child(div().min_w_0().flex_1().child(dots)),
            )
            .children(mixer)
            .into_any_element()
    }

    // -- The logo ----------------------------------------------------------------------------------

    /// Tiles of the logo, each with one thing of it changed by `with`.
    fn logos<T: Copy + PartialEq + 'static>(
        s: &Settings,
        options: &[(T, &'static str, &'static str)],
        now: T,
        with: fn(&mut Settings, T),
    ) -> Vec<Choice> {
        let side = theme::scaled_px(34.);
        options
            .iter()
            .map(|&(value, es, en)| {
                let mut s = s.clone();
                with(&mut s, value);
                let look = brand::logo_look(&s);
                Choice {
                    name: named(es, en).into_owned(),
                    help: String::new(),
                    picked: value == now,
                    face: Shown::Bare(
                        logo::logo(side, look, logo::Face::default()).into_any_element(),
                    ),
                    pick: setting(move |st| with(st, value)),
                }
            })
            .collect()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the choices of the logo, top to bottom"
    )]
    fn logo(&self, s: &Settings, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = s.logo_shape.has_face();
        let (mask, mouth) = (s.logo_mask.unwrap_or(own), s.logo_mouth.unwrap_or(own));
        let check = |id: &'static str, name: Name, on: bool, apply: fn(&mut Settings, bool)| {
            Checkbox::new(id, name.into_owned(), on)
                .key_stop()
                .on_toggle(move |on, _, cx| set(cx, |st| apply(st, on)))
                .px(theme::s_12())
                .py(theme::s_8())
                .rounded(theme::r_8())
                .border_1()
                .border_color(if on { theme::signal() } else { theme::line() })
                .when(on, |d| d.bg(theme::signal_wash()))
        };
        let mut rows = vec![
            theme::type_page_section(div())
                .child(t!("studio.logo").into_owned())
                .into_any_element(),
            note(t!("studio.logo_desc")),
            heading(t!("settings.logo_shape")),
            self.choose(
                "logo-shape",
                t!("settings.logo_shape"),
                0,
                Self::logos(s, &SHAPES, s.logo_shape, |st, v| st.logo_shape = v),
                window,
                cx,
            ),
            heading(t!("settings.logo_eyes")),
            self.choose(
                "logo-eyes",
                t!("settings.logo_eyes"),
                0,
                Self::logos(s, &EYES, s.logo_eyes, |st, v| st.logo_eyes = v),
                window,
                cx,
            ),
            div()
                .flex()
                .gap(theme::s_8())
                .child(check("logo-mask", t!("studio.mask"), mask, |st, on| {
                    st.logo_mask = Some(on);
                }))
                .child(check("logo-mouth", t!("studio.mouth"), mouth, |st, on| {
                    st.logo_mouth = Some(on);
                }))
                .into_any_element(),
            rule(),
        ];
        rows.push(self.logo_color(
            LogoRow {
                id: "logo-head",
                name: t!("settings.logo_head"),
                free: Free::Head,
                own: theme::fixed(brand::HEAD).into(),
                auto: true,
                colors: &HEADS[1..],
                now: s.logo_head,
                apply: |st, v| st.logo_head = v,
            },
            window,
            cx,
        ));
        rows.push(self.logo_color(
            LogoRow {
                id: "logo-ink",
                name: t!("settings.logo_ink"),
                free: Free::Ink,
                own: half_and_half(),
                auto: true,
                colors: &INKS,
                now: s.logo_ink,
                apply: |st, v| st.logo_ink = v,
            },
            window,
            cx,
        ));
        if mask {
            let row = LogoRow {
                id: "logo-mask-color",
                name: t!("studio.mask_color"),
                free: Free::Mask,
                own: half_and_half(),
                auto: true,
                colors: &HEADS,
                now: s.logo_mask_color,
                apply: |st, v| st.logo_mask_color = v,
            };
            rows.push(self.logo_color(row, window, cx));
        }
        if mouth {
            let row = LogoRow {
                id: "logo-mouth-color",
                name: t!("studio.mouth_color"),
                free: Free::Mouth,
                own: half_and_half(),
                auto: true,
                colors: &INKS,
                now: s.logo_mouth_color,
                apply: |st, v| st.logo_mouth_color = v,
            };
            rows.push(self.logo_color(row, window, cx));
        }
        rows.push(rule());
        rows.push(heading(t!("settings.logo_motion")));
        let motions = [
            (
                LogoMotion::Pointer,
                t!("logo.motion_pointer"),
                t!("studio.motion_pointer"),
            ),
            (
                LogoMotion::Own,
                t!("logo.motion_own"),
                t!("studio.motion_own"),
            ),
            (
                LogoMotion::Mixed,
                t!("logo.motion_mixed"),
                t!("studio.motion_mixed"),
            ),
            (
                LogoMotion::Still,
                t!("logo.motion_still"),
                t!("studio.motion_still"),
            ),
        ]
        .into_iter()
        .map(|(motion, name, desc)| Choice {
            name: name.into_owned(),
            help: desc.into_owned(),
            picked: s.logo_motion == motion,
            face: Shown::Words,
            pick: setting(move |st| st.logo_motion = motion),
        })
        .collect();
        rows.push(self.choose(
            "logo-motion",
            t!("settings.logo_motion"),
            2,
            motions,
            window,
            cx,
        ));
        rows
    }

    fn logo_color(&self, row: LogoRow, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let apply = row.apply;
        let choice = |name: Name, value: LogoColor, face| Choice {
            name: name.into_owned(),
            help: String::new(),
            picked: row.now == value,
            face,
            pick: setting(move |st| apply(st, value)),
        };
        let mut options = vec![choice(
            t!("settings.accent"),
            LogoColor::Accent,
            Shown::Color(theme::signal().into(), Some(Icon::LetterA)),
        )];
        if row.auto {
            let own = Shown::Color(row.own, None);
            options.insert(0, choice(t!("logo.own_color"), LogoColor::Auto, own));
        }
        options.extend(row.colors.iter().map(|&c| {
            let face = Shown::Color(theme::fixed(c).into(), None);
            choice(Cow::Owned(Accent::hex(c)), LogoColor::Color(c), face)
        }));
        let own = matches!(row.now, LogoColor::Color(c) if !row.colors.contains(&c));
        self.row_of_colors(row.id, row.name, options, Some((row.free, own)), window, cx)
    }

    // -- Boberto -----------------------------------------------------------------------------------

    /// A drawing of the engine's, `width` by `height`.
    fn art(&self, art: Art, (w, h): (f32, f32), window: &Window, cx: &mut App) -> AnyElement {
        let sharp = window.scale_factor();
        let image = self.boberto.update(cx, |b, cx| b.art(art, sharp, cx));
        div()
            .w(px(w))
            .h(px(h))
            .flex_none()
            .children(
                image.map(|image| img(image).size_full().object_fit(gpui::ObjectFit::Contain)),
            )
            .into_any_element()
    }

    /// The lists of a part that has several, as a small row of tabs.
    fn axes(
        &self,
        id: &'static str,
        names: &[Name],
        at: usize,
        pick: fn(&mut Self, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let options = names
            .iter()
            .enumerate()
            .map(|(ix, name)| {
                let this = this.clone();
                Choice {
                    name: name.to_string(),
                    help: String::new(),
                    picked: ix == at,
                    face: Shown::Under,
                    pick: Rc::new(move |cx: &mut App| {
                        let _ = this.update(cx, |this, cx| {
                            pick(this, ix);
                            this.turned();
                            cx.notify();
                        });
                    }),
                }
            })
            .collect();
        div()
            .w_full()
            .border_b_1()
            .border_color(theme::line())
            .child(
                self.group(id, Cow::Borrowed("Boberto"), 0, options, window, cx)
                    .gap(theme::s_24()),
            )
            .into_any_element()
    }

    fn boberto(&self, s: &Settings, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = Checkbox::new(
            "boberto-shown",
            t!("settings.boberto").into_owned(),
            s.boberto_shown,
        )
        .key_stop()
        .on_toggle(|on, _, cx| set(cx, |st| st.boberto_shown = on));
        let this = cx.entity().downgrade();
        let parts = PARTS
            .iter()
            .map(|&part| {
                let this = this.clone();
                Choice {
                    name: part_name(part).into_owned(),
                    help: String::new(),
                    picked: self.part == part,
                    face: Shown::Tab(part_icon(part)),
                    pick: Rc::new(move |cx: &mut App| {
                        let _ = this.update(cx, |this, cx| {
                            this.part = part;
                            this.turned();
                            cx.notify();
                        });
                    }),
                }
            })
            .collect();
        let columns = u16::try_from(PARTS.len()).unwrap_or(1);
        let parts = track().child(
            self.group(
                "studio-parts",
                t!("studio.boberto"),
                columns,
                parts,
                window,
                cx,
            )
            .gap(theme::s_2()),
        );
        let mut rows = vec![shown.into_any_element(), parts.into_any_element()];
        rows.extend(match self.part {
            Part::Gestures => self.gestures(cx),
            Part::Looks => self.looks(window, cx),
            Part::Visor => self.visor(window, cx),
            Part::Accessory => self.accessory(window, cx),
            Part::Scene => self.scene(window, cx),
            Part::Interaction => self.interaction(window, cx),
            Part::Borders => self.borders(window, cx),
        });
        rows
    }

    fn gestures(&self, cx: &App) -> Vec<AnyElement> {
        let catalog = Rc::clone(&self.boberto.read(cx).catalog);
        let options = self.items(&catalog.gestures, "", "playGesture", |item| {
            Shown::Sign(item.icon.clone())
        });
        vec![
            note(t!("studio.gestures_desc")),
            rule(),
            Self::buttons("studio-gesture", 6, false, options),
        ]
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the choices of his looks, top to bottom"
    )]
    fn looks(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        let names = [
            t!("studio.material"),
            t!("settings.boberto_skin"),
            t!("settings.logo_eyes"),
            t!("studio.effects"),
        ];
        let axes = self.axes(
            "studio-looks",
            &names,
            self.looks,
            |this, ix| this.looks = ix,
            window,
            cx,
        );
        let mut rows = vec![axes];
        match self.looks {
            0 => {
                let none = Item {
                    name: t!("studio.no_material").into_owned(),
                    ..Item::default()
                };
                let options = std::iter::once(&none)
                    .chain(&catalog.materials)
                    .map(|item| {
                        let id = (!item.id.is_empty()).then_some(&item.id);
                        let art = Art::Material(item.id.clone());
                        Choice {
                            name: item.name.clone(),
                            help: String::new(),
                            picked: item.id == state.material,
                            face: Shown::Picture(84., self.art(art, (80., 80.), window, cx)),
                            pick: engine(&self.boberto, "setCharacter", json!([id])),
                        }
                    })
                    .collect();
                rows.push(self.choose(
                    "studio-material",
                    t!("studio.material"),
                    4,
                    options,
                    window,
                    cx,
                ));
            }
            1 => {
                rows.push(note(t!("studio.body_note")));
                let options = self.colors(&catalog.skins, &state.skin, "setSkin");
                rows.push(self.row_of_colors(
                    "studio-skin",
                    t!("settings.boberto_skin"),
                    options,
                    Some((Free::Skin, state.skin == "custom")),
                    window,
                    cx,
                ));
            }
            2 => {
                let mut eyes = vec![Item {
                    id: "auto".into(),
                    name: t!("studio.automatic").into_owned(),
                    ..Item::default()
                }];
                eyes.extend(catalog.eyes.iter().cloned());
                let options = self.colors(&eyes, &state.eyes, "setEyeColor");
                rows.push(self.row_of_colors(
                    "studio-eyes",
                    t!("settings.logo_eyes"),
                    options,
                    None,
                    window,
                    cx,
                ));
            }
            _ => {
                let toggles = |target: &'static str, items: &[Item], on: &[String]| {
                    items
                        .iter()
                        .map(|item| Choice {
                            name: item.name.clone(),
                            help: item.help.clone(),
                            picked: on.contains(&item.id),
                            face: Shown::Words,
                            pick: engine(&self.boberto, "toggleFx", json!([target, item.id])),
                        })
                        .collect::<Vec<_>>()
                };
                if state.material.is_empty() {
                    let glow = catalog
                        .glows
                        .iter()
                        .map(|item| Choice {
                            name: item.name.clone(),
                            help: String::new(),
                            picked: item.id.eq_ignore_ascii_case(&state.glow),
                            face: if item.id.starts_with('#') {
                                Shown::Color(color(&item.id).into(), None)
                            } else {
                                Shown::Color(half_and_half(), None)
                            },
                            pick: engine(&self.boberto, "setGlow", json!(["body", item.id])),
                        })
                        .collect();
                    let body = toggles("body", &catalog.body_effects, &state.body_effects);
                    rows.push(heading(t!("settings.boberto_skin")));
                    rows.push(Self::buttons("studio-body-fx", 3, true, body));
                    let name = t!("studio.glow");
                    rows.push(self.row_of_colors("studio-glow", name, glow, None, window, cx));
                } else {
                    rows.push(note(t!("studio.effects_note")));
                }
                let hat = toggles("acc", &catalog.hat_effects, &state.hat_effects);
                rows.push(heading(t!("settings.boberto_outfit")));
                rows.push(Self::buttons("studio-hat-fx", 3, true, hat));
            }
        }
        rows
    }

    fn visor(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        let styles = catalog
            .visors
            .iter()
            .map(|item| {
                let art = Art::Visor(item.id.clone());
                Choice {
                    name: item.name.clone(),
                    help: String::new(),
                    picked: item.id == state.visor,
                    face: Shown::Picture(84., self.art(art, (80., 80.), window, cx)),
                    pick: engine(&self.boberto, "setVisor", json!([{ "estilo": item.id }])),
                }
            })
            .collect();
        let mut rows = vec![
            note(t!("studio.visor_desc")),
            rule(),
            self.choose("studio-visor", t!("studio.visor"), 4, styles, window, cx),
        ];
        if state.visor != "ninguno" {
            let tints = GLASSES
                .iter()
                .map(|&(hex, name)| Choice {
                    name: name.to_owned(),
                    help: String::new(),
                    picked: hex.eq_ignore_ascii_case(&state.visor_color),
                    face: Shown::Color(color(hex).into(), None),
                    pick: engine(&self.boberto, "setVisor", json!([{ "color": hex }])),
                })
                .collect();
            let own = !GLASSES
                .iter()
                .any(|(hex, _)| hex.eq_ignore_ascii_case(&state.visor_color));
            rows.push(self.row_of_colors(
                "studio-glass",
                t!("studio.glass"),
                tints,
                Some((Free::Glass, own)),
                window,
                cx,
            ));
        }
        rows
    }

    fn accessory(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        let names = [t!("studio.model"), t!("studio.color"), t!("studio.detail")];
        let axes = self.axes(
            "studio-accessory",
            &names,
            self.accessory,
            |this, ix| this.accessory = ix,
            window,
            cx,
        );
        let list = match self.accessory {
            0 => {
                let options = self.items(&catalog.hats, &state.hat, "setHat", |item| {
                    Shown::Sign(item.icon.clone())
                });
                self.choose("studio-hat", t!("studio.model"), 6, options, window, cx)
            }
            1 => {
                let options = self.colors(&catalog.hat_colors, &state.hat_color, "setHatColor");
                let name = t!("studio.color");
                self.row_of_colors("studio-hat-color", name, options, None, window, cx)
            }
            _ => {
                let options = self.colors(&catalog.hat_details, &state.hat_detail, "setHatColor2");
                let name = t!("studio.detail");
                self.row_of_colors("studio-hat-detail", name, options, None, window, cx)
            }
        };
        vec![axes, list]
    }

    fn scene(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        let options = catalog
            .backs
            .iter()
            .map(|item| Choice {
                name: item.name.clone(),
                help: item.help.clone(),
                picked: item.id == state.back,
                face: Shown::Picture(
                    66.,
                    self.art(Art::Back(item.id.clone(), 116, 62), (116., 62.), window, cx),
                ),
                pick: engine(&self.boberto, "setFondo", json!([item.id])),
            })
            .collect();
        let mut rows = vec![
            note(t!("studio.scene_desc")),
            rule(),
            self.choose("studio-back", t!("studio.scene"), 4, options, window, cx),
        ];
        if state.back != "ninguno" {
            let (boberto, id) = (self.boberto.clone(), state.back.clone());
            let slide = crate::slider::slider(
                state.back_opacity / 100.,
                Rc::clone(&self.sliding),
                Rc::new(move |at: f32, _: &mut Window, cx: &mut App| {
                    let to = (at * 100.).round();
                    boberto.read(cx).call("setFondoOpacidad", json!([id, to]));
                }),
            )
            .w(theme::scaled_px(220.));
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .text_size(theme::fs_13())
                    .child(
                        div()
                            .font_weight(theme::FW_STRONG)
                            .child(t!("settings.background_opacity").into_owned()),
                    )
                    .child(slide)
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(format!("{:.0}%", state.back_opacity)),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    fn interaction(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        // Picked, he shows what it is.
        let options = |items: &[Item], now: &str, field: &'static str| {
            items
                .iter()
                .map(|item| {
                    let (boberto, id) = (self.boberto.clone(), item.id.clone());
                    Choice {
                        name: format!("{}  {}", item.icon, item.name),
                        help: item.help.clone(),
                        picked: item.id == now,
                        face: Shown::Words,
                        pick: Rc::new(move |cx: &mut App| {
                            let b = boberto.read(cx);
                            b.call("setInteraccion", json!([{ field: id }]));
                            b.try_out(field);
                        }),
                    }
                })
                .collect::<Vec<_>>()
        };
        let pointer = options(&catalog.cursor, &state.cursor, "cursor");
        let click = options(&catalog.click, &state.click, "clic");
        vec![
            heading(t!("studio.on_pointer")),
            self.choose(
                "studio-pointer",
                t!("studio.on_pointer"),
                3,
                pointer,
                window,
                cx,
            ),
            heading(t!("studio.on_click")),
            self.choose("studio-click", t!("studio.on_click"), 3, click, window, cx),
        ]
    }

    fn borders(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (catalog, state) = {
            let b = self.boberto.read(cx);
            (Rc::clone(&b.catalog), Rc::clone(&b.state))
        };
        let focus = self.focus_of("studio-border", cx);
        let focused = focus.is_focused(window);
        let keys = focused && window.last_input_was_keyboard();
        let picks = catalog
            .borders
            .iter()
            .map(|item| engine(&self.boberto, "setBorde", json!([item.id])))
            .collect();
        let at = catalog.borders.iter().position(|b| b.id == state.border);
        let tiles = catalog
            .borders
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                let picked = at == Some(ix);
                let id = item.id.clone();
                let art = Art::Border(item.id.clone(), 116, 62);
                let option = Choice {
                    name: item.name.clone(),
                    help: item.help.clone(),
                    picked,
                    face: Shown::Picture(66., self.art(art, (116., 62.), window, cx)),
                    pick: engine(&self.boberto, "setBorde", json!([item.id])),
                };
                option_tile(("studio-border", ix), option, gpui::Role::RadioButton)
                    .when(
                        focused && picked,
                        gpui::StatefulInteractiveElement::aria_active_descendant,
                    )
                    .when(keys && picked, |d| d.shadow(theme::focus_ring()))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over {
                            this.tried = Some(id.clone());
                        } else if this.tried.as_ref() == Some(&id) {
                            this.tried = None;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        vec![
            note(t!("studio.borders_desc")),
            rule(),
            radio_group_with(
                "studio-border",
                t!("studio.borders"),
                &focus,
                picks,
                at,
                tiles,
            )
            .grid()
            .grid_cols(4)
            .into_any_element(),
        ]
    }

    // -- The stage ---------------------------------------------------------------------------------

    fn stage(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let pane = self.stage.get();
        if pane.width < px(40.) {
            return div().into_any_element();
        }
        match self.tab {
            StudioTab::Palette => mini_app(pane),
            StudioTab::Wheel => self.wheel_stage(&settings(cx), cx),
            StudioTab::Orb => self.orb_stage(&settings(cx), window, cx),
            StudioTab::Cursor => self.cursor_stage(&settings(cx), window, cx),
            StudioTab::Logo => self.logo.clone().into_any_element(),
            StudioTab::Boberto => {
                let high = (pane.height - theme::scaled_px(130.)).min(pane.width * 0.776);
                let wide = pane.width - theme::s_24();
                let spot = Spot::centered(size(wide, high.max(px(60.))));
                let unit = f32::from(spot.unit);
                let sharp = companion::sharpness(spot.unit, window);
                let told = self.told.replace(unit);
                self.boberto.update(cx, |b, cx| {
                    b.seen(f32::from(theme::scaled_px(4.6)), sharp, cx);
                    if told != Some(unit) {
                        b.stage(Some(unit));
                    }
                });
                let scene = companion::scene(
                    &self.boberto,
                    spot,
                    self.tried.as_deref(),
                    true,
                    self.since,
                    window,
                    cx,
                );
                let look = self.boberto.read(cx).state.look.clone();
                let corner = Rc::clone(&self.corner);
                let boberto = self.boberto.clone();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::s_24())
                    .child(
                        div()
                            .id("studio-stage")
                            .debug_selector(|| "studio-stage".to_owned())
                            .relative()
                            .child(scene)
                            .child(companion::watch_pointer(
                                &self.boberto,
                                spot,
                                &self.inside,
                                &self.corner,
                            ))
                            .on_click(move |e: &ClickEvent, _, cx| {
                                let (x, y) =
                                    companion::on_canvas(e.position() - corner.get(), spot);
                                boberto.read(cx).click(x, y);
                            }),
                    )
                    .child(
                        div()
                            .px(theme::s_12())
                            .py(theme::s_6())
                            .flex()
                            .items_center()
                            .gap(theme::s_8())
                            .rounded(theme::R_FULL)
                            .border_1()
                            .border_color(theme::line())
                            .bg(theme::card())
                            .child(
                                theme::type_mono(div())
                                    .text_color(theme::text_muted())
                                    .child("LOOK"),
                            )
                            .child(
                                div()
                                    .text_size(theme::fs_13())
                                    .font_weight(theme::FW_STRONG)
                                    .child(look),
                            ),
                    )
                    .into_any_element()
            }
        }
    }

    fn header(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let focus = self.focus_of("studio-tabs", cx);
        let keys = focus.is_focused(window) && window.last_input_was_keyboard();
        let picks = TABS
            .iter()
            .map(|&tab| {
                let this = this.clone();
                let pick: OnPick = Rc::new(move |cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.show(tab, cx));
                });
                pick
            })
            .collect();
        let tabs = TABS
            .iter()
            .enumerate()
            .map(|(ix, &tab)| {
                let (icon, name) = match tab {
                    StudioTab::Palette => (Icon::Accent, t!("studio.palette")),
                    StudioTab::Logo => (Icon::Smile, t!("studio.logo")),
                    StudioTab::Boberto => (Icon::KfUser, t!("studio.boberto")),
                    StudioTab::Wheel => (Icon::Wheel, t!("studio.wheel")),
                    StudioTab::Orb => (Icon::Orb, t!("studio.orb")),
                    StudioTab::Cursor => (Icon::Cursor, t!("studio.cursor")),
                };
                let on = self.tab == tab;
                tab_look(div().id(("studio-tab", ix)), on)
                    .debug_selector(move || format!("studio-tab-{ix}"))
                    .a11y(gpui::Role::RadioButton, name.clone().into_owned())
                    .aria_toggled(crate::a11y::toggled(on))
                    .h(theme::height_for_text(38., 1., 14.))
                    .px(theme::s_16())
                    .gap(theme::s_8())
                    .text_size(theme::fs_14())
                    .cursor_pointer()
                    .when(on && keys, |d| d.shadow(theme::focus_ring()))
                    .child(tab_icon(icon, theme::s_16(), on))
                    .child(name.into_owned())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show(tab, cx)))
                    .into_any_element()
            })
            .collect();
        let at = TABS.iter().position(|&t| t == self.tab);
        div()
            .flex_none()
            .h(theme::scaled_px(72.))
            .px(theme::s_16())
            .flex()
            .items_center()
            .gap(theme::s_12())
            .border_b_1()
            .border_color(theme::line())
            .child(theme::type_dialog_title(div()).child(t!("studio.title").into_owned()))
            .child(div().flex_1())
            .child(
                track().child(
                    radio_group_with("studio-tabs", t!("studio.title"), &focus, picks, at, tabs)
                        .gap(theme::s_4()),
                ),
            )
            .child(
                IconButton::new("studio-close", Icon::Close, t!("studio.close").into_owned())
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            )
            .into_any_element()
    }

    fn footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let (times, to) = self.went_back.clone();
        div()
            .id("studio-foot")
            .a11y(gpui::Role::Group, t!("studio.saved"))
            .a11y_announce_each(times, move || (times > 0).then_some(to))
            .flex_none()
            .px(theme::s_24())
            .py(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_8())
            .border_t_1()
            .border_color(theme::line())
            .child(
                div()
                    .size(theme::s_6())
                    .rounded(theme::R_FULL)
                    .bg(theme::synced()),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(t!("studio.saved").into_owned()),
            )
            .child(
                Button::new("studio-new", t!("studio.as_new").into_owned())
                    .variant(ButtonVariant::Subtle)
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.said_back(t!("studio.as_new").into_owned(), cx);
                        this.go_back(&Settings::default(), BTreeMap::new(), cx);
                    })),
            )
            .child(
                Button::new("studio-reset", t!("studio.reset").into_owned())
                    .key_stop()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let boberto = this.before.boberto.clone();
                        this.said_back(t!("studio.reset").into_owned(), cx);
                        this.go_back(&this.before.settings, boberto, cx);
                    })),
            )
            .into_any_element()
    }
}

/// A color row of the logo.
struct LogoRow {
    id: &'static str,
    name: Name,
    free: Free,
    /// What "its own color" shows.
    own: Background,
    /// It has a color of its own.
    auto: bool,
    colors: &'static [u32],
    now: LogoColor,
    apply: fn(&mut Settings, LogoColor),
}

const HEADS: [u32; 7] = [
    0x0e_1015, 0xf4_f4f5, 0x26_84ff, 0x10_b981, 0xf5_9e0b, 0x8b_5cf6, 0xf4_3f5e,
];
const INKS: [u32; 7] = [
    0xf4_f4f5, 0x0e_1015, 0x22_d3ee, 0x39_ff14, 0xf5_9e0b, 0xf4_3f5e, 0xa7_8bfa,
];
const GLASSES: [(&str, &str); 8] = [
    ("#111c34", "Medianoche"),
    ("#365983", "Acero"),
    ("#008a98", "Laguna"),
    ("#1c825a", "Jade"),
    ("#713ac2", "Amatista"),
    ("#b32d68", "Frambuesa"),
    ("#cd493d", "Coral"),
    ("#ce852a", "Ámbar"),
];

/// A name in Spanish, or else in English: the figures' names aren't in the other languages.
fn named(es: &'static str, en: &'static str) -> Name {
    Cow::Borrowed(if rust_i18n::locale().starts_with("es") {
        es
    } else {
        en
    })
}

const SHAPES: [(LogoShape, &str, &str); 14] = [
    (LogoShape::Hex, "Hexágono", "Hexagon"),
    (LogoShape::Circle, "Círculo", "Circle"),
    (LogoShape::Squircle, "Squircle", "Squircle"),
    (LogoShape::Diamond, "Rombo", "Diamond"),
    (LogoShape::Ghost, "Fantasma", "Ghost"),
    (LogoShape::Blob, "Gota blanda", "Blob"),
    (LogoShape::Pebble, "Piedra", "Pebble"),
    (LogoShape::Cloud, "Nube", "Cloud"),
    (LogoShape::Drop, "Gota", "Drop"),
    (LogoShape::Clover, "Trébol", "Clover"),
    (LogoShape::Flower, "Flor", "Flower"),
    (LogoShape::Star, "Estrella", "Star"),
    (LogoShape::Burst, "Destello", "Burst"),
    (LogoShape::Heart, "Corazón", "Heart"),
];
const EYES: [(LogoEyes, &str, &str); 6] = [
    (LogoEyes::Oval, "Ovalados", "Oval"),
    (LogoEyes::Pill, "Píldora", "Pill"),
    (LogoEyes::Round, "Redondos", "Round"),
    (LogoEyes::Happy, "Contentos", "Happy"),
    (LogoEyes::Line, "Línea", "Line"),
    (LogoEyes::Pixel, "Píxel", "Pixel"),
];

fn dot_size() -> Pixels {
    theme::scaled_px(26.)
}

/// One option of a choice, which a click picks.
#[expect(clippy::too_many_lines, reason = "one tile, with everything it shows")]
fn option_tile(
    id: (&'static str, usize),
    option: Choice,
    role: gpui::Role,
) -> gpui::Stateful<gpui::Div> {
    let Choice {
        name,
        help,
        picked,
        face,
        pick,
    } = option;
    let tip = if matches!(face, Shown::Words | Shown::Under | Shown::Chip(_)) {
        String::new()
    } else if help.is_empty() {
        name.clone()
    } else {
        help.clone()
    };
    let word = |name: String| {
        div()
            .w_full()
            .truncate()
            .text_center()
            .text_size(theme::fs_12())
            .when(picked, |d| d.font_weight(theme::FW_STRONG))
            .child(name)
    };
    let base = div()
        .id(id)
        .debug_selector(move || format!("{}-{}", id.0, id.1))
        .a11y(role, name.clone())
        .when(role != gpui::Role::Button, |d| {
            d.aria_toggled(crate::a11y::toggled(picked))
        })
        .cursor_pointer()
        .on_click(move |_: &ClickEvent, _, cx| pick(cx));
    let card = |d: gpui::Stateful<gpui::Div>| {
        d.min_w_0()
            .rounded(theme::r_8())
            .border_1()
            .border_color(if picked {
                theme::signal()
            } else {
                theme::clear()
            })
            .bg(if picked {
                theme::signal_wash()
            } else {
                theme::wash()
            })
            .when(!picked, |d| d.hover(|s| s.bg(theme::wash_strong())))
    };
    let tile = match face {
        Shown::Color(fill, letter) => {
            let dot = swatch_dot(dot_size(), fill)
                .flex()
                .items_center()
                .justify_center()
                // Drawn, not written: a letter is as far off the middle as its font leaves it.
                .children(letter.map(|letter| {
                    svg()
                        .path(letter.path())
                        .flex_none()
                        .size(theme::scaled_px(14.))
                        .text_color(theme::on_signal())
                }));
            base.rounded(theme::R_FULL)
                .child(swatch_ring(picked, dot.into_any_element()))
        }
        Shown::Bare(art) => card(base).p(theme::s_4()).child(art),
        Shown::Sign(sign) => card(base)
            .h(theme::height_for_text(66., 1., 12.))
            .px(theme::s_4())
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::s_4())
            .child(div().text_size(theme::fs_20()).child(sign))
            .child(word(name)),
        Shown::Picture(high, art) => card(base)
            .p(theme::s_4())
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_4())
            .child(
                div()
                    .h(px(high))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(art),
            )
            .child(word(name)),
        Shown::Tab(icon) => tab_look(base, picked)
            .min_w_0()
            .h(theme::height_for_text(58., 1., 12.))
            .px(theme::s_2())
            .flex_col()
            .gap(theme::s_6())
            .text_size(theme::fs_12())
            .child(tab_icon(icon, theme::s_20(), picked))
            .child(div().max_w_full().truncate().child(name)),
        Shown::Under => base
            .relative()
            .h(theme::height_for_text(36., 1., 13.))
            .px(theme::s_2())
            .flex()
            .items_center()
            .text_size(theme::fs_13())
            .font_weight(theme::FW_STRONG)
            .map(|d| {
                if picked {
                    d.text_color(theme::text()).child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(-1.))
                            .h(px(2.))
                            .rounded(theme::R_FULL)
                            .bg(theme::signal()),
                    )
                } else {
                    d.text_color(theme::text_muted())
                        .hover(|s| s.text_color(theme::text()))
                }
            })
            .child(name),
        Shown::Chip(before) => card(base)
            .h(theme::h_ctl())
            .px(theme::s_12())
            .flex()
            .items_center()
            .gap(theme::s_8())
            .text_size(theme::fs_13())
            .when(picked, |d| d.font_weight(theme::FW_STRONG))
            .children(before)
            .child(name),
        Shown::Words => card(base)
            .p(theme::s_12())
            .flex()
            .flex_col()
            .gap(theme::s_4())
            .child(
                div()
                    .text_size(theme::fs_13())
                    .font_weight(theme::FW_STRONG)
                    .child(name),
            )
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .child(help),
            ),
    };
    tile.when(!tip.is_empty(), |d| {
        d.tooltip(crate::workspace::tooltip(tip))
    })
}

/// The app in small, in the palette's colors.
fn mini_app(pane: Size<Pixels>) -> AnyElement {
    let bar = |w: f32, color: gpui::Rgba| {
        div()
            .w(theme::scaled_px(w))
            .h(theme::s_8())
            .flex_none()
            .rounded(theme::R_FULL)
            .bg(color)
    };
    let row = |icon: Icon, w: f32, here: bool| {
        div()
            .h(theme::h_ctl())
            .px(theme::s_8())
            .flex()
            .items_center()
            .gap(theme::s_8())
            .rounded(theme::r_8())
            .when(here, |d| d.bg(theme::signal_wash()))
            .child(
                svg()
                    .path(icon.path())
                    .size(theme::s_16())
                    .text_color(if here {
                        theme::signal()
                    } else {
                        theme::text_muted()
                    }),
            )
            .child(bar(
                w,
                if here {
                    theme::text()
                } else {
                    theme::text_disabled()
                },
            ))
    };
    let wide = (pane.width - theme::s_32() * 2.).min(theme::scaled_px(620.));
    div()
        .w(wide)
        .h(wide * 0.66)
        .flex()
        .rounded(theme::r_12())
        .overflow_hidden()
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::frame_solid())
        .child(
            div()
                .w(wide * 0.3)
                .flex_none()
                .p(theme::s_12())
                .flex()
                .flex_col()
                .gap(theme::s_4())
                .child(row(Icon::KfHome, 60., false))
                .child(row(Icon::KfDocuments, 82., true))
                .child(row(Icon::KfDownload, 70., false))
                .child(row(Icon::KfPictures, 54., false))
                .child(row(Icon::Drive, 76., false)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .my(theme::s_8())
                .mr(theme::s_8())
                .p(theme::s_16())
                .flex()
                .flex_col()
                .gap(theme::s_8())
                .rounded(theme::r_8())
                .bg(theme::paper())
                .child(
                    div()
                        .pb(theme::s_8())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(bar(120., theme::text()))
                        .child(
                            div()
                                .px(theme::s_12())
                                .py(theme::s_6())
                                .rounded(theme::r_8())
                                .bg(theme::signal())
                                .child(bar(48., theme::on_signal())),
                        ),
                )
                .child(row(Icon::Folder, 130., false))
                .child(row(Icon::Folder, 96., true))
                .child(row(Icon::Folder, 150., false))
                .child(row(Icon::Image, 112., false))
                .child(row(Icon::PageLine, 84., false)),
        )
        .into_any_element()
}

/// The options of the open tab. A view of its own: Boberto moves on the stage beside it, and
/// these, a hundred small drawings, stay as they were painted.
struct Options {
    studio: gpui::WeakEntity<Studio>,
}

impl Render for Options {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        let s = settings(cx);
        let made = self.studio.update(cx, |studio, cx| {
            let rows = match studio.tab {
                StudioTab::Palette => studio.palette(&s, window, cx),
                StudioTab::Logo => studio.logo(&s, window, cx),
                StudioTab::Boberto => studio.boberto(&s, window, cx),
                StudioTab::Wheel => studio.wheel(&s, window, cx),
                StudioTab::Orb => studio.orb(&s, window, cx),
                StudioTab::Cursor => studio.cursor(&s, window, cx),
            };
            (rows, studio.scroll.clone())
        });
        let list = div().id("studio-scroll").size_full();
        let Ok((rows, scroll)) = made else {
            return list;
        };
        list.overflow_y_scroll()
            .track_scroll(&scroll)
            .px(theme::s_24())
            .py(theme::s_16())
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .children(rows.into_iter().map(|row| div().flex_none().child(row)))
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::redraw::drawing(cx.entity_id());
        if self.tab != StudioTab::Boberto {
            self.give_back(cx);
        }
        crate::keynav::set_view(Some(self.scroll.clone()));
        let view = window.viewport_size();
        let wide = (view.width - theme::s_32() * 2.).min(theme::scaled_px(1320.));
        let high = (view.height - theme::s_32() * 2.).min(theme::scaled_px(820.));
        // Side by side, or one over the other in a narrow window.
        let beside = wide >= theme::scaled_px(860.);
        let stage = if self.leaving {
            div().into_any_element()
        } else {
            self.stage(window, cx)
        };
        let measure = {
            let (size, this) = (Rc::clone(&self.stage), cx.entity().downgrade());
            canvas(
                move |bounds, _, cx| {
                    if size.replace(bounds.size) != bounds.size {
                        cx.defer(move |cx| {
                            let _ = this.update(cx, |_, cx| cx.notify());
                        });
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0()
        };
        let header = self.header(window, cx);
        let footer = self.footer(cx);
        let title: SharedString = t!("studio.title").into_owned().into();
        Dialog::new("studio", title)
            .header(header)
            .leaving(self.leaving.then(|| "studio-leave".into()))
            .key_context(CONTEXT)
            .focus_scope(&self.focus)
            .on_action(cx.listener(|this, _: &StudioClose, _, cx| this.close(cx)))
            .on_dismiss(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.close(cx)))
            .w(wide)
            .h(high)
            .p(px(0.))
            .gap(px(0.))
            .overflow_hidden()
            .border_1()
            .border_color(theme::line_strong())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(!beside, gpui::Styled::flex_col)
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .overflow_hidden()
                            .map(|d| {
                                if beside {
                                    d.w(wide * 0.544).h_full().border_r_1()
                                } else {
                                    d.w_full().h(high * 0.36).border_b_1()
                                }
                            })
                            .border_color(theme::line())
                            .bg(theme::frame_solid())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(measure)
                            .child(stage),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .child(
                                        self.options
                                            .clone()
                                            .cached(gpui::StyleRefinement::default().size_full()),
                                    )
                                    .child(crate::scrollbar::scrollbar(
                                        self.scroll.clone(),
                                        Rc::clone(&self.bar),
                                    )),
                            )
                            .child(footer),
                    ),
            )
    }
}
