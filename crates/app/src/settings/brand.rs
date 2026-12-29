// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! The user's logo, as the settings keep it.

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
