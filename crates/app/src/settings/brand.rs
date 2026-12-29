// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The user's logo, the wheel's look and the orb, as the settings keep them.

use serde::{Deserialize, Serialize};

use super::Accent;

/// The outline of the logo's head; `arke_ui::components::logo::Shape`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LogoShape {
    #[default]
    Hex,
    Circle,
    Squircle,
    Diamond,
    Ghost,
    Blob,
    Pebble,
    Cloud,
    Drop,
    Clover,
    Flower,
    Star,
    Burst,
    Heart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LogoEyes {
    #[default]
    Pill,
    Oval,
    Round,
    Happy,
    Line,
    Pixel,
}

impl LogoShape {
    /// Its head has a mask and a mouth unless they are taken off.
    pub(crate) const fn has_face(self) -> bool {
        matches!(self, Self::Hex)
    }
}

/// What the logo's eyes do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LogoMotion {
    /// They follow the pointer near them, and look around by themselves otherwise.
    #[default]
    Mixed,
    /// They follow the pointer all over the window.
    Pointer,
    /// They look around and blink.
    Own,
    Still,
}

/// A color of the logo: its own, the accent, or one of the user's. Stored as `"auto"`,
/// `"accent"` or `"#rrggbb"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub(crate) enum LogoColor {
    #[default]
    Auto,
    Accent,
    Color(u32),
}

impl From<String> for LogoColor {
    fn from(text: String) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "accent" => Self::Accent,
            other => Accent::parse_hex(other).map_or(Self::Auto, Self::Color),
        }
    }
}

impl From<LogoColor> for String {
    fn from(color: LogoColor) -> Self {
        match color {
            LogoColor::Auto => "auto".into(),
            LogoColor::Accent => "accent".into(),
            LogoColor::Color(color) => Accent::hex(color).to_ascii_lowercase(),
        }
    }
}

/// Whose shape the pointer has in the app's windows (`cursor.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PointerShape {
    #[default]
    System,
    Arrow,
    Tip,
    Ring,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PointerSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl PointerSize {
    /// Its side at 100%.
    pub(crate) const fn side(self) -> u16 {
        match self {
            Self::Small => 20,
            Self::Medium => 26,
            Self::Large => 32,
        }
    }
}

/// The pointer in the app's windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Pointer {
    pub(crate) shape: PointerShape,
    pub(crate) size: PointerSize,
    pub(crate) color: LogoColor,
    /// One more line around it, of the other tone.
    pub(crate) edge: bool,
}

impl Default for Pointer {
    fn default() -> Self {
        Self {
            shape: PointerShape::System,
            size: PointerSize::Medium,
            color: LogoColor::Accent,
            edge: false,
        }
    }
}

/// How the wheel of a drag looks (`explorer/dnd/wheel/skin.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WheelSkin {
    #[default]
    Classic,
    Glass,
    Neon,
    Aurora,
    Radar,
    Bubbles,
    Petals,
    Line,
    Vinyl,
    Gem,
    Dial,
    Rainbow,
    Halo,
    Prism,
    Orbit,
    Hologram,
    Silk,
    Relief,
}

/// The two colors of the orb.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OrbPalette {
    /// The accent, and violet.
    Theme,
    Carmine,
    Boreal,
    Indigo,
    Ice,
    /// [`Orb::main`] and [`Orb::reflex`].
    #[default]
    Own,
}

impl OrbPalette {
    /// Its colors, unless they are the theme's or the user's.
    pub(crate) const fn colors(self) -> Option<(u32, u32)> {
        match self {
            Self::Theme | Self::Own => None,
            Self::Carmine => Some((0xed_204d, 0xff_a263)),
            Self::Boreal => Some((0x07_9e93, 0x8d_86fe)),
            Self::Indigo => Some((0x5c_73f4, 0xee_79bd)),
            Self::Ice => Some((0x49_affb, 0xb6_edef)),
        }
    }
}

/// How fast the orb goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OrbPace {
    Still,
    Soft,
    Normal,
    #[default]
    Quick,
}

impl OrbPace {
    pub(crate) const fn speed(self) -> f32 {
        match self {
            Self::Still => 0.,
            Self::Soft => 0.5,
            Self::Normal => 1.,
            Self::Quick => 1.5,
        }
    }
}

/// `BuzzAgent`'s orb: its design, background and what the pointer does to it by the numbers they
/// have there, and as it comes there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Orb {
    pub(crate) design: u8,
    pub(crate) palette: OrbPalette,
    pub(crate) main: LogoColor,
    pub(crate) reflex: LogoColor,
    /// Its body's color; [`LogoColor::Auto`] is the design's own.
    pub(crate) body: LogoColor,
    pub(crate) back: u8,
    pub(crate) pointer: u8,
    pub(crate) pace: OrbPace,
}

impl Orb {
    pub(crate) const DESIGNS: u8 = 12;
    pub(crate) const BACKS: u8 = 10;
    pub(crate) const POINTERS: u8 = 5;
    /// The most of the user's own that are kept.
    pub(crate) const KEPT: usize = 24;
}

impl Default for Orb {
    fn default() -> Self {
        Self {
            design: 7,
            palette: OrbPalette::default(),
            main: LogoColor::Color(0xa7_8bfa),
            reflex: LogoColor::Color(0x10_b981),
            body: LogoColor::Color(0x0e_1015),
            back: 3,
            pointer: 2,
            pace: OrbPace::default(),
        }
    }
}
