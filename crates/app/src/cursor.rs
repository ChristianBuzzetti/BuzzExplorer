// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The pointer the user picks in the Studio, with the shapes `BuzzAgent`'s has
//! (`personalizar.js`). It is the app's own: the system's stays as it is everywhere else, and in
//! what the system itself draws over the app, such as a drag out to other programs.

use std::sync::Arc;

use gpui::{App, CursorStyle, Global, RenderImage, Window};

use crate::platform::sys::{OwnCursor, set_own_cursors};
use crate::settings::{LogoColor, Pointer, PointerShape};
use crate::theme;

/// What it says of what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Normal,
    Link,
    Text,
    Grab,
    Grabbing,
    Columns,
    Rows,
}

const STYLES: [(CursorStyle, Kind); 11] = [
    (CursorStyle::Arrow, Kind::Normal),
    (CursorStyle::PointingHand, Kind::Link),
    (CursorStyle::IBeam, Kind::Text),
    (CursorStyle::OpenHand, Kind::Grab),
    (CursorStyle::ClosedHand, Kind::Grabbing),
    (CursorStyle::ResizeLeft, Kind::Columns),
    (CursorStyle::ResizeRight, Kind::Columns),
    (CursorStyle::ResizeLeftRight, Kind::Columns),
    (CursorStyle::ResizeColumn, Kind::Columns),
    (CursorStyle::ResizeUpDown, Kind::Rows),
    (CursorStyle::ResizeRow, Kind::Rows),
];

/// The pictures are drawn on a square this large.
const BOX: u16 = 32;

/// A shape in a color, `edge` with one more line around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Look {
    pub(crate) shape: PointerShape,
    pub(crate) color: u32,
    pub(crate) edge: bool,
}

impl Look {
    pub(crate) fn of(pointer: Pointer) -> Self {
        let color = match pointer.color {
            LogoColor::Color(color) => color,
            LogoColor::Auto | LogoColor::Accent => theme::hex_of(theme::signal()),
        };
        Self {
            shape: pointer.shape,
            color,
            edge: pointer.edge,
        }
    }

    /// Its picture for `kind`, and the point of [`BOX`] that points.
    fn draw(self, kind: Kind) -> (String, (u16, u16)) {
        const HAND: &str = "M10 16V5.3a2.4 2.4 0 0 1 4.8 0V12c1-2 4.1-1.8 4.6.8 1.4-1.9 4.1-1.1 \
            4.5 1.1 1.9-1.3 4.1-.2 4.1 2.2v3.2c0 4.2-1 6.6-3.4 9.2H12.8c-2.3-3.7-6.6-8.4-8.7-11.6\
            -1.6-2.7 1-5 3.5-3.2Z";
        const OPEN: &str = "M9 17 7 8a2.2 2.2 0 0 1 4.4-.9L13 14l-.5-9a2.3 2.3 0 0 1 4.6-.2l.5 9 \
            .9-7.7a2.2 2.2 0 0 1 4.4.6l-.8 8 1.7-5a2.1 2.1 0 0 1 4 1.3l-2 10q-.6 4-4 7H12L3.7 \
            17.6c-1.7-2.8 1.5-5 3.5-2.8Z";
        const CLOSED: &str = "M8 15v-4a2.5 2.5 0 0 1 5-1V8a2.5 2.5 0 0 1 5 0v1a2.5 2.5 0 0 1 5 1v2\
            a2.3 2.3 0 0 1 4.6.4v6Q27 23 23 27H12l-7-8c-2.7-3 0-6 3-4Z";
        const COLUMNS: &str = "M4 16h24M9 11l-5 5 5 5m14-10 5 5-5 5M16 6v20";
        match kind {
            Kind::Normal => match self.shape {
                PointerShape::Tip => (self.solid("M4 3L27 16.5L16.2 18.3L10.6 28Z", ""), (4, 3)),
                PointerShape::Ring => {
                    let ring = self.line("M26 16a10 10 0 1 1-20 0a10 10 0 1 1 20 0Z");
                    let (color, border) = (hex(self.color), hex(self.border()));
                    let dot = format!(
                        r#"<circle cx="16" cy="16" r="2.6" fill="{color}" stroke="{border}" stroke-width="1.3"/>"#
                    );
                    (ring + &dot, (16, 16))
                }
                PointerShape::Arrow | PointerShape::System => (
                    self.solid("M5 3L24 18H15.8L20.4 27L15.9 29L11.4 19.9L5 26Z", ""),
                    (5, 3),
                ),
            },
            Kind::Link => (
                self.solid(HAND, "M14.8 12v4m4.6-3.2v3.9m4.5-2.8v3.5"),
                (12, 3),
            ),
            Kind::Grab => (self.solid(OPEN, "M10 17q4 0 6 4"), (16, 16)),
            Kind::Grabbing => (
                self.solid(CLOSED, "M13 10v4m5-5v5m5-2v3M8 15h5q3 0 3 3l-4 1"),
                (16, 16),
            ),
            Kind::Text => (self.line("M11 4h10M16 4v24M11 28h10"), (16, 16)),
            Kind::Columns => (self.line(COLUMNS), (16, 16)),
            Kind::Rows => {
                let line = self.line(COLUMNS);
                (
                    format!(r#"<g transform="rotate(90 16 16)">{line}</g>"#),
                    (16, 16),
                )
            }
        }
    }

    /// What its lines are drawn with: dark, but for a color too dark for that. By the same rule as
    /// `BuzzAgent`'s (`textoAcento`), which finds more colors light than [`theme::ink_on`] does.
    fn border(self) -> u32 {
        let part = |shift: u32| {
            let part = f64::from((self.color >> shift) & 0xff) / 255.;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        let light = 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0);
        if light <= 0.179 {
            0xff_ffff
        } else if light < 0.2 {
            0
        } else {
            0x0b_0f14
        }
    }

    fn solid(self, shape: &str, detail: &str) -> String {
        let border = self.border();
        let around = if border > 0x80_0000 {
            0x10_151e
        } else {
            0xff_ffff
        };
        let (color, border) = (hex(self.color), hex(border));
        let edge = if self.edge {
            let around = hex(around);
            format!(r#"<path d="{shape}" stroke="{around}" stroke-width="3.5"/>"#)
        } else {
            String::new()
        };
        format!(
            r#"<g stroke-linejoin="round" stroke-linecap="round" fill="{color}">{edge}<path d="{shape}" stroke="{border}" stroke-width="1.55"/><path d="{detail}" fill="none" stroke="{border}" stroke-width="1.35"/></g>"#
        )
    }

    fn line(self, shape: &str) -> String {
        let (color, border) = (hex(self.color), hex(self.border()));
        format!(
            r#"<g fill="none" stroke-linejoin="round" stroke-linecap="round"><path stroke="{border}" stroke-width="4.5" d="{shape}"/><path stroke="{color}" stroke-width="2" d="{shape}"/></g>"#
        )
    }
}

fn hex(color: u32) -> String {
    format!("#{color:06x}")
}

/// `look` for `kind`, `side` pixels large, and its pixel that points.
pub(crate) fn picture(
    look: Look,
    kind: Kind,
    side: u32,
    cx: &App,
) -> Option<(Arc<RenderImage>, (u32, u32))> {
    let (art, (x, y)) = look.draw(kind);
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {BOX} {BOX}">{art}</svg>"#
    );
    let image = cx
        .svg_renderer()
        // It draws that many times as large by itself.
        .render_single_frame(svg.as_bytes(), gpui::SMOOTH_SVG_SCALE_FACTOR.recip())
        .map_err(|e| log::warn!("the pointer's picture: {e}"))
        .ok()?;
    let at = |v: u16| (side * u32::from(v) + u32::from(BOX) / 2) / u32::from(BOX);
    Some((image, (at(x), at(y))))
}

/// The look and size the pointer has now; none while it is the system's.
struct Applied(Option<(Look, u32)>);
impl Global for Applied {}

/// Has the pointer be `pointer`, as sharp as `window`'s screen is, unless it is already.
pub(crate) fn follow(pointer: Pointer, window: &Window, cx: &mut App) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most a few hundred pixels"
    )]
    let side = (f32::from(pointer.size.side()) * window.scale_factor()).round() as u32;
    let wanted = (pointer.shape != PointerShape::System).then(|| (Look::of(pointer), side));
    if cx.try_global::<Applied>().and_then(|now| now.0) == wanted {
        return;
    }
    cx.set_global(Applied(wanted));
    let cursors: Vec<(CursorStyle, OwnCursor)> = wanted
        .into_iter()
        .flat_map(|(look, side)| STYLES.map(|(style, kind)| (style, kind, look, side)))
        .filter_map(|(style, kind, look, side)| {
            let (image, at) = picture(look, kind, side, cx)?;
            let pixels = image.as_bytes(0)?.to_vec();
            Some((style, OwnCursor { side, at, pixels }))
        })
        .collect();
    set_own_cursors(&cursors);
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// As `BuzzAgent`'s: only a dark pointer has white lines.
    #[test]
    fn a_light_enough_pointer_has_dark_lines() {
        let border = |color| {
            let look = Look {
                shape: PointerShape::Arrow,
                color,
                edge: false,
            };
            look.border()
        };
        for color in [
            0xf4_3f5e, 0x26_84ff, 0x10_b981, 0xf5_9e0b, 0x22_d3ee, 0xf4_f4f5,
        ] {
            assert_eq!(border(color), 0x0b_0f14, "{color:06x}");
        }
        assert_eq!(border(0x0e_1015), 0xff_ffff);
        assert_eq!(border(0x75_7575), 0xff_ffff);
        assert_eq!(border(0x77_7777), 0);
        assert_eq!(border(0x8b_5cf6), 0);
    }

    /// Each has something to see, and points where something of it is.
    #[gpui::test]
    fn each_is_drawn_where_it_points(cx: &mut TestAppContext) {
        cx.update(|cx| {
            for shape in [PointerShape::Arrow, PointerShape::Tip, PointerShape::Ring] {
                for edge in [false, true] {
                    let look = Look {
                        shape,
                        color: 0x26_84ff,
                        edge,
                    };
                    for (_, kind) in STYLES {
                        for side in [20, 39] {
                            let (image, (x, y)) = picture(look, kind, side, cx).unwrap();
                            let pixels = image.as_bytes(0).unwrap();
                            assert_eq!(pixels.len(), (side * side * 4) as usize, "{kind:?}");
                            let there = |x: u32, y: u32| pixels[((y * side + x) * 4 + 3) as usize];
                            let near = (x.saturating_sub(2)..=(x + 2).min(side - 1))
                                .flat_map(|x| (y..=(y + 2).min(side - 1)).map(move |y| (x, y)))
                                .any(|(x, y)| there(x, y) > 100);
                            assert!(near, "{shape:?} {kind:?} {side}");
                        }
                    }
                }
            }
        });
    }
}
