// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The Studio's tab of the orb, with the choices `BuzzAgent`'s has (`orbe-estudio.js`): its
//! design, ready combinations and the user's own, the background, what the pointer does, its
//! colors and how fast it goes.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use arke_platform::orb::{Backdrop, Look, ROOM};
use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, prelude::*};

use super::{
    AnyElement, App, Background, Button, ButtonVariant, Choice, ClickEvent, Context, Free, Icon,
    LogoColor, LogoRow, Pixels, Point, Rc, Settings, Shown, Studio, Window, canvas, div, heading,
    img, linear_color_stop, linear_gradient, named, note, rule, set, setting, swatch_dot, theme,
};
use crate::orb::{Drawing, Hand, Still};
use crate::settings::{Orb, OrbPace, OrbPalette};

/// By their numbers: the settings keep those.
const DESIGNS: [(&str, &str, &str, &str); 12] = [
    ("Órbita", "Orbit", "Anillos inclinados", "Tilted rings"),
    ("Cristal", "Crystal", "Facetas de vidrio", "Glass facets"),
    ("Ondas", "Waves", "Relieve ondulado", "Wavy relief"),
    ("Horizonte", "Horizon", "Disco de luz", "Disc of light"),
    (
        "Aurora polar",
        "Polar lights",
        "Cortinas polares",
        "Polar curtains",
    ),
    ("Eclipse", "Eclipse", "Corona de plasma", "Plasma corona"),
    ("Galaxia", "Galaxy", "Espiral de polvo", "Spiral of dust"),
    (
        "Ámbar",
        "Amber",
        "Vidrio ahumado y estrellas",
        "Smoked glass and stars",
    ),
    (
        "Nácar",
        "Pearl",
        "Reflejos iridiscentes",
        "Iridescent gleams",
    ),
    (
        "Latido",
        "Heartbeat",
        "Filamentos de voz",
        "Threads of voice",
    ),
    ("Mercurio", "Mercury", "Metal líquido", "Liquid metal"),
    ("Trama", "Mesh", "Red de pulsos", "Net of pulses"),
];
/// The order they are shown in.
const GALLERY: [u8; 12] = [7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5, 6];
const BACKS: [(&str, &str); 10] = [
    ("Liso", "Plain"),
    ("Retícula", "Grid"),
    ("Horizonte", "Horizon"),
    ("Seda", "Silk"),
    ("Órbitas", "Orbits"),
    ("Prisma", "Prism"),
    ("Nebulosa", "Nebula"),
    ("Topografía", "Contours"),
    ("Abanico", "Fan"),
    ("Vitral", "Stained glass"),
];
const POINTERS: [(&str, &str); 5] = [
    ("Sin efecto", "None"),
    ("Luz", "Light"),
    ("Lente", "Lens"),
    ("Rayos", "Rays"),
    ("Remolino", "Whirl"),
];
const PALETTES: [(OrbPalette, &str, &str); 6] = [
    (OrbPalette::Theme, "Del tema", "The theme's"),
    (OrbPalette::Carmine, "Carmín", "Carmine"),
    (OrbPalette::Boreal, "Aurora", "Aurora"),
    (OrbPalette::Indigo, "Índigo", "Indigo"),
    (OrbPalette::Ice, "Hielo", "Ice"),
    (OrbPalette::Own, "A medida", "Your own"),
];
/// A name, a design, a palette, a background and what the pointer does.
type Mix = ((&'static str, &'static str), u8, OrbPalette, u8, u8);
const MIXES: [Mix; 12] = [
    (("Boreal", "Boreal"), 4, OrbPalette::Boreal, 3, 2),
    (("Tormenta", "Storm"), 5, OrbPalette::Indigo, 6, 3),
    (("Glaciar", "Glacier"), 1, OrbPalette::Ice, 9, 1),
    (("Solar", "Solar"), 3, OrbPalette::Carmine, 2, 3),
    (("Espiral", "Spiral"), 6, OrbPalette::Indigo, 4, 4),
    (("Marea", "Tide"), 2, OrbPalette::Boreal, 7, 2),
    (("Satélite", "Satellite"), 0, OrbPalette::Ice, 8, 1),
    (("Ocaso", "Sunset"), 7, OrbPalette::Carmine, 0, 1),
    (("Perla", "Pearl"), 8, OrbPalette::Boreal, 3, 2),
    (("Pulso", "Pulse"), 9, OrbPalette::Indigo, 1, 4),
    (("Cromo", "Chrome"), 10, OrbPalette::Ice, 0, 2),
    (("Nexo", "Nexus"), 11, OrbPalette::Boreal, 4, 3),
];
const TONES: [u32; 9] = [
    0x0e_1015, 0xf4_f4f5, 0x26_84ff, 0x10_b981, 0xf5_9e0b, 0x8b_5cf6, 0xf4_3f5e, 0x22_d3ee,
    0xa7_8bfa,
];
/// Changes closer than this are one, as while a color is dragged.
const ONE: Duration = Duration::from_millis(600);
/// The most changes that can be undone.
const UNDONE: usize = 40;

/// Its two colors.
pub(super) fn tones(orb: &Orb) -> (u32, u32) {
    let theme = (theme::hex_of(theme::signal()), 0x81_8cf8);
    if let Some(colors) = orb.palette.colors() {
        return colors;
    }
    let own = |color: LogoColor, theme: u32| match color {
        LogoColor::Color(color) => color,
        LogoColor::Auto | LogoColor::Accent => theme,
    };
    if orb.palette == OrbPalette::Own {
        (own(orb.main, theme.0), own(orb.reflex, theme.1))
    } else {
        theme
    }
}

pub(crate) fn look(orb: &Orb) -> Look {
    let (main, reflex) = tones(orb);
    Look {
        design: orb.design.min(Orb::DESIGNS - 1),
        light: !theme::is_dark(),
        surface: theme::hex_of(theme::frame_solid()),
        main,
        reflex,
        body: match orb.body {
            LogoColor::Color(color) => Some(color),
            LogoColor::Accent => Some(theme::hex_of(theme::signal())),
            LogoColor::Auto => None,
        },
        pointer: orb.pointer.min(Orb::POINTERS - 1),
    }
}

fn slope(orb: &Orb) -> Background {
    let (main, reflex) = tones(orb);
    linear_gradient(
        135.,
        linear_color_stop(theme::fixed(main), 0.),
        linear_color_stop(theme::fixed(reflex), 1.),
    )
}

/// With one of its colors changed, the other as it was, and both the user's from then on.
pub(super) fn with_tone(orb: &mut Orb, main: Option<LogoColor>, reflex: Option<LogoColor>) {
    let now = tones(orb);
    orb.main = main.unwrap_or(LogoColor::Color(now.0));
    orb.reflex = reflex.unwrap_or(LogoColor::Color(now.1));
    orb.palette = OrbPalette::Own;
}

/// The orbs there were before this one, and after it once it is gone back from.
pub(super) struct History {
    now: Orb,
    at: Option<Instant>,
    past: Vec<Orb>,
    next: Vec<Orb>,
}

impl History {
    pub(super) const fn new(now: Orb) -> Self {
        Self {
            now,
            at: None,
            past: Vec::new(),
            next: Vec::new(),
        }
    }

    fn note(&mut self, now: Orb, at: Instant) {
        if self.now == now {
            return;
        }
        let same = self
            .at
            .is_some_and(|last| at.saturating_duration_since(last) < ONE);
        if !same {
            if self.past.len() == UNDONE {
                self.past.remove(0);
            }
            self.past.push(self.now);
        }
        self.next.clear();
        (self.now, self.at) = (now, Some(at));
    }

    fn go(&mut self, back: bool) -> Option<Orb> {
        let (from, to) = if back {
            (&mut self.past, &mut self.next)
        } else {
            (&mut self.next, &mut self.past)
        };
        let orb = from.pop()?;
        to.push(std::mem::replace(&mut self.now, orb));
        self.at = None;
        Some(orb)
    }
}

/// Where the orb was taken by the pointer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    from: Point<Pixels>,
    turns: bool,
}

impl Studio {
    pub(super) fn orb_history(orb: Orb) -> RefCell<History> {
        RefCell::new(History::new(orb))
    }

    fn still(
        &self,
        what: Still,
        drawing: Drawing,
        (w, h): (Pixels, Pixels),
        cx: &mut App,
    ) -> AnyElement {
        let image = self.orb.update(cx, |orb, _| orb.still(what, drawing));
        div()
            .w(w)
            .h(h)
            .flex_none()
            .rounded(theme::r_4())
            .overflow_hidden()
            .children(image.map(|image| img(image).size_full()))
            .into_any_element()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the choices of the orb, top to bottom"
    )]
    pub(super) fn orb(
        &self,
        s: &Settings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let orb = s.orb;
        self.orbs.borrow_mut().note(orb, Instant::now());
        let sharp = window.scale_factor();
        let pixels = |side: Pixels| super::orb::pixels(side, sharp);
        let side = theme::scaled_px(72.);
        let designs = GALLERY
            .iter()
            .map(|&design| {
                let (es, en, about, said) = DESIGNS[usize::from(design)];
                let drawing = Drawing::Orb(
                    pixels(side),
                    Look {
                        design,
                        pointer: 0,
                        ..look(&orb)
                    },
                );
                let art = self.still(Still::Design(design), drawing, (side, side), cx);
                Choice {
                    name: named(es, en).into_owned(),
                    help: named(about, said).into_owned(),
                    picked: orb.design == design,
                    face: Shown::Picture(f32::from(side), art),
                    pick: setting(move |st| st.orb.design = design),
                }
            })
            .collect();
        let (wide, high) = (theme::scaled_px(84.), theme::scaled_px(46.));
        let (main, reflex) = tones(&orb);
        let backs = (0..Orb::BACKS)
            .map(|kind| {
                let (es, en) = BACKS[usize::from(kind)];
                let drawing = Drawing::Back(Backdrop {
                    kind,
                    width: pixels(wide),
                    height: pixels(high),
                    scale: sharp,
                    surface: theme::hex_of(theme::paper()),
                    main,
                    reflex,
                    sample: true,
                });
                let art = self.still(Still::Back(kind), drawing, (wide, high), cx);
                Choice {
                    name: named(es, en).into_owned(),
                    help: String::new(),
                    picked: orb.back == kind,
                    face: Shown::Picture(f32::from(high), art),
                    pick: setting(move |st| st.orb.back = kind),
                }
            })
            .collect();
        let pointers = (0..Orb::POINTERS)
            .map(|kind| {
                let (es, en) = POINTERS[usize::from(kind)];
                chip(
                    named(es, en).into_owned(),
                    None,
                    orb.pointer == kind,
                    move |orb| {
                        orb.pointer = kind;
                    },
                )
            })
            .collect();
        let palettes = PALETTES
            .iter()
            .map(|&(palette, es, en)| {
                let shown = slope(&Orb { palette, ..orb });
                chip(
                    named(es, en).into_owned(),
                    Some(shown),
                    orb.palette == palette,
                    move |orb| orb.palette = palette,
                )
            })
            .collect();
        let paces = [
            (OrbPace::Still, t!("studio.pace_still")),
            (OrbPace::Soft, t!("studio.pace_soft")),
            (OrbPace::Normal, t!("studio.pace_normal")),
            (OrbPace::Quick, t!("studio.pace_quick")),
        ]
        .into_iter()
        .map(|(pace, name)| {
            chip(name.into_owned(), None, orb.pace == pace, move |orb| {
                orb.pace = pace;
            })
        })
        .collect();
        let tone = |id, name, free, now, auto, apply| LogoRow {
            id,
            name,
            free,
            own: super::half_and_half(),
            auto,
            colors: &TONES,
            now,
            apply,
        };
        let shown = |own: LogoColor, now: u32| match own {
            LogoColor::Accent if orb.palette == OrbPalette::Own => own,
            _ => LogoColor::Color(now),
        };
        let mut rows = vec![
            theme::type_page_section(div())
                .child(t!("studio.orb").into_owned())
                .into_any_element(),
            note(t!("studio.orb_desc")),
            heading(t!("studio.design")),
            self.choose("orb-design", t!("studio.design"), 4, designs, window, cx),
        ];
        rows.extend(self.mixes(s, window, cx));
        rows.extend([
            rule(),
            heading(t!("studio.backdrop")),
            self.choose("orb-back", t!("studio.backdrop"), 5, backs, window, cx),
            heading(t!("studio.on_pointer")),
            self.choose(
                "orb-pointer",
                t!("studio.on_pointer"),
                0,
                pointers,
                window,
                cx,
            ),
            rule(),
            heading(t!("studio.colors")),
            self.choose("orb-palette", t!("studio.colors"), 0, palettes, window, cx),
        ]);
        for row in [
            tone(
                "orb-main",
                t!("studio.color_main"),
                Free::OrbMain,
                shown(orb.main, main),
                false,
                (|st, color| with_tone(&mut st.orb, Some(color), None)) as fn(&mut Settings, _),
            ),
            tone(
                "orb-reflex",
                t!("studio.color_reflex"),
                Free::OrbReflex,
                shown(orb.reflex, reflex),
                false,
                |st, color| with_tone(&mut st.orb, None, Some(color)),
            ),
            tone(
                "orb-body",
                t!("studio.color_body"),
                Free::OrbBody,
                orb.body,
                true,
                |st, color| st.orb.body = color,
            ),
        ] {
            rows.push(self.logo_color(row, window, cx));
        }
        rows.extend([
            act(
                "orb-invert",
                t!("studio.invert").into_owned(),
                Icon::Refresh,
            )
            .disabled(main == reflex)
            .on_click(|_: &ClickEvent, _, cx| {
                set(cx, |st| {
                    let (main, reflex) = tones(&st.orb);
                    let own = LogoColor::Color;
                    with_tone(&mut st.orb, Some(own(reflex)), Some(own(main)));
                });
            })
            .into_any_element(),
            heading(t!("studio.pace")),
            self.choose("orb-pace", t!("studio.pace"), 0, paces, window, cx),
        ]);
        rows
    }

    /// The combinations, the user's own, and undo and redo.
    fn mixes(&self, s: &Settings, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let orb = s.orb;
        let mixes = MIXES
            .iter()
            .map(|&((es, en), design, palette, back, pointer)| {
                let made = move |orb: &Orb| Orb {
                    design,
                    palette,
                    back,
                    pointer,
                    ..*orb
                };
                chip(
                    named(es, en).into_owned(),
                    Some(slope(&made(&orb))),
                    made(&orb) == orb,
                    move |orb| *orb = made(orb),
                )
            })
            .collect();
        let kept: Vec<AnyElement> = s
            .orbs
            .iter()
            .enumerate()
            .map(|(ix, &own)| self.kept_orb(ix, own, own == orb, cx))
            .collect();
        let (undo, redo) = {
            let orbs = self.orbs.borrow();
            (!orbs.past.is_empty(), !orbs.next.is_empty())
        };
        let full = s.orbs.len() >= Orb::KEPT || s.orbs.contains(&orb);
        let turn = |back: bool| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                let to = this.orbs.borrow_mut().go(back);
                if let Some(orb) = to {
                    set(cx, |st| st.orb = orb);
                }
            })
        };
        let row = || div().flex().flex_wrap().items_center().gap(theme::s_8());
        let mut rows = vec![
            heading(t!("studio.mixes")),
            self.choose("orb-mix", t!("studio.mixes"), 0, mixes, window, cx),
        ];
        if !kept.is_empty() {
            rows.push(row().children(kept).into_any_element());
        }
        rows.push(
            row()
                .child(
                    act(
                        "orb-surprise",
                        t!("studio.surprise").into_owned(),
                        Icon::Smile,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        // Which one is as good as any: the clock's last digits choose.
                        let some = this.since.elapsed().subsec_micros() as usize;
                        set(cx, |st| {
                            let others: Vec<&Mix> =
                                MIXES.iter().filter(|mix| mix.1 != st.orb.design).collect();
                            let &(_, design, palette, back, pointer) = others[some % others.len()];
                            st.orb = Orb {
                                design,
                                palette,
                                back,
                                pointer,
                                ..st.orb
                            };
                        });
                    })),
                )
                .child(
                    act("orb-keep", t!("studio.keep").into_owned(), Icon::Pin)
                        .disabled(full)
                        .on_click(|_: &ClickEvent, _, cx| {
                            set(cx, |st| st.orbs.insert(0, st.orb));
                        }),
                )
                .child(
                    act("orb-undo", t!("menu.undo").into_owned(), Icon::ArrowLeft)
                        .disabled(!undo)
                        .on_click(turn(true)),
                )
                .child(
                    act("orb-redo", t!("studio.redo").into_owned(), Icon::ArrowRight)
                        .disabled(!redo)
                        .on_click(turn(false)),
                )
                .into_any_element(),
        );
        rows
    }

    /// One the user keeps: a click makes it the orb, its cross lets it go.
    fn kept_orb(&self, ix: usize, own: Orb, picked: bool, cx: &Context<Self>) -> AnyElement {
        let of = |names: (&'static str, &'static str)| named(names.0, names.1);
        let design = DESIGNS[usize::from(own.design.min(Orb::DESIGNS - 1))];
        let name = format!(
            "{} · {}",
            of((design.0, design.1)),
            of(BACKS[usize::from(own.back.min(Orb::BACKS - 1))])
        );
        let drop = t!("filter.remove_named", name = name).into_owned();
        let focus = self.focus.clone();
        div()
            .flex()
            .items_center()
            .rounded(theme::r_8())
            .bg(if picked {
                theme::signal_wash()
            } else {
                theme::wash()
            })
            .child(
                Button::new(("orb-kept", ix), name)
                    .variant(ButtonVariant::Subtle)
                    .key_stop()
                    .on_click(move |_: &ClickEvent, _, cx| set(cx, |st| st.orb = own)),
            )
            .child(
                crate::components::IconButton::new(("orb-drop", ix), Icon::Close, drop)
                    .key_stop()
                    .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                        // Its own button goes with it.
                        window.focus(&focus, cx);
                        set(cx, |st| st.orbs.retain(|other| *other != own));
                    })),
            )
            .into_any_element()
    }

    pub(super) fn orb_stage(
        &self,
        s: &Settings,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pane = self.stage.get();
        let sharp = window.scale_factor();
        let ball = (pane.width * 0.5).min(pane.height * 0.56);
        let side = ball * ROOM;
        let look = self::look(&s.orb);
        let picture = self.orb.update(cx, |orb, cx| {
            orb.seen(look, pixels(side, sharp), s.orb.pace.speed(), cx);
            orb.picture.clone()
        });
        let scene = Drawing::Back(Backdrop {
            kind: s.orb.back.min(Orb::BACKS - 1),
            width: pixels(pane.width, sharp),
            height: pixels(pane.height, sharp),
            scale: sharp,
            surface: look.surface,
            main: look.main,
            reflex: look.reflex,
            sample: false,
        });
        let behind = self.orb.update(cx, |orb, _| orb.still(Still::Scene, scene));
        let design = DESIGNS[usize::from(look.design)];
        let palette = PALETTES.iter().find(|p| p.0 == s.orb.palette);
        let back = BACKS[usize::from(s.orb.back.min(Orb::BACKS - 1))];
        let said = [
            named(design.0, design.1),
            palette.map_or_default(|p| named(p.1, p.2)),
            named(back.0, back.1),
        ]
        .join(" · ");
        div()
            .id("studio-orb")
            .debug_selector(|| "studio-orb".to_owned())
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .when(self.held.get().is_some(), gpui::Styled::cursor_grabbing)
            .children(behind.map(|image| img(image).absolute().inset_0().size_full()))
            .children(picture.map(|image| img(image).size(side).flex_none()))
            .child(self.watch_orb(ball, cx))
            .child(
                div()
                    .absolute()
                    .bottom(theme::s_16())
                    .px(theme::s_12())
                    .py(theme::s_6())
                    .rounded(theme::R_FULL)
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::card())
                    .text_size(theme::fs_13())
                    .font_weight(theme::FW_STRONG)
                    .child(said),
            )
            .into_any_element()
    }

    /// Tells the orb, `ball` across in the middle, of the pointer over the stage.
    fn watch_orb(&self, ball: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (orb, held, inside) = (
            self.orb.clone(),
            Rc::clone(&self.held),
            Rc::clone(&self.inside),
        );
        let this = cx.entity().downgrade();
        let radius = ball / 2.;
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let middle = bounds.center();
                let from = move |at: Point<Pixels>| {
                    ((at.x - middle.x) / radius, (middle.y - at.y) / radius)
                };
                window.on_mouse_event({
                    let (orb, held) = (orb.clone(), Rc::clone(&held));
                    move |e: &MouseDownEvent, phase, _, cx: &mut App| {
                        let (h, v) = from(e.position);
                        if phase == gpui::DispatchPhase::Bubble
                            && e.button == MouseButton::Left
                            && h * h + v * v <= 1.15
                        {
                            held.set(Some(Held {
                                from: e.position,
                                turns: false,
                            }));
                            orb.read(cx).hand(Hand::Take);
                        }
                    }
                });
                window.on_mouse_event({
                    let (orb, held) = (orb.clone(), Rc::clone(&held));
                    move |_: &MouseUpEvent, phase, _, cx: &mut App| {
                        if phase == gpui::DispatchPhase::Capture && held.take().is_some() {
                            orb.read(cx).hand(Hand::Drop);
                            let _ = this.update(cx, Self::redraw_stage);
                        }
                    }
                });
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx: &mut App| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    if let Some(taken) = held.get() {
                        let by = e.position - taken.from;
                        if taken.turns || f32::from(by.x).hypot(f32::from(by.y)) >= 4. {
                            held.set(Some(Held {
                                turns: true,
                                ..taken
                            }));
                            orb.read(cx).hand(Hand::Turn(by.x / ball, by.y / ball));
                        }
                        return;
                    }
                    let over = bounds.contains(&e.position);
                    if over {
                        let (h, v) = from(e.position);
                        orb.read(cx).hand(Hand::At(h, v));
                    } else if inside.get() {
                        orb.read(cx).hand(Hand::Gone);
                    }
                    inside.set(over);
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// How many pixels of a screen `side` is.
fn pixels(side: Pixels, sharp: f32) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a side on the screen"
    )]
    let pixels = (f32::from(side) * sharp).round().clamp(1., 4096.) as u32;
    pixels
}

/// A choice in a line, with its colors before its name.
fn chip(
    name: String,
    colors: Option<Background>,
    picked: bool,
    apply: impl Fn(&mut Orb) + 'static,
) -> Choice {
    let dot = colors.map(|colors| swatch_dot(theme::scaled_px(15.), colors).into_any_element());
    Choice {
        name,
        help: String::new(),
        picked,
        face: Shown::Chip(dot),
        pick: setting(move |st| apply(&mut st.orb)),
    }
}

fn act(id: &'static str, name: String, icon: Icon) -> Button {
    Button::new(id, name).icon(icon).key_stop()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_one_color_keeps_the_other() {
        let mut orb = Orb {
            palette: OrbPalette::Ice,
            ..Orb::default()
        };
        with_tone(&mut orb, Some(LogoColor::Color(1)), None);
        assert_eq!(orb.palette, OrbPalette::Own);
        assert_eq!(tones(&orb), (1, 0xb6_edef));
    }

    #[test]
    fn what_is_dragged_is_undone_at_once() {
        let first = Orb::default();
        let with = |design| Orb { design, ..first };
        let start = Instant::now();
        let mut history = History::new(first);
        history.note(with(1), start);
        history.note(with(2), start + ONE * 2);
        history.note(with(3), start + ONE * 2 + ONE / 4);
        assert_eq!(history.go(true), Some(with(1)));
        assert_eq!(history.go(true), Some(first));
        assert_eq!(history.go(true), None);
        assert_eq!(history.go(false), Some(with(1)));
        assert_eq!(history.go(false), Some(with(3)));
        history.note(with(3), start + ONE * 9);
        assert_eq!(history.go(true), Some(with(1)), "the same is no change");
    }
}
