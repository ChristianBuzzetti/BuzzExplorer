// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! `BuzzAgent`'s orb: what a picture of it is made from. Each system draws it its own way
//! (`windows/orb.rs`); the animation is the app's.

/// What the orb is, apart from the moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Which of its 12 designs, as `BuzzAgent` numbers them.
    pub design: u8,
    /// On a light theme.
    pub light: bool,
    /// The colors (`0xRRGGBB`) of what is behind it, its own, and what it reflects.
    pub surface: u32,
    /// See `surface`.
    pub main: u32,
    /// See `surface`.
    pub reflex: u32,
    /// Its body's, unless it is the design's.
    pub body: Option<u32>,
    /// What the pointer does to it: 1 light, 2 lens, 3 rays, 4 whirl.
    pub pointer: u8,
}

/// The orb at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// Its phase, in seconds of its own.
    pub time: f32,
    /// How lively it is, up to 1.
    pub voice: f32,
    /// Where it looks, each from -1 to 1 (up is positive).
    pub gaze: [f32; 2],
    /// The pointer on it, how strongly it is felt, and the phase of that.
    pub pointer: [f32; 4],
    /// How it is turned: three axes, one after another.
    pub facing: [f32; 9],
}

impl Default for Moment {
    fn default() -> Self {
        Self {
            time: 0.58,
            voice: 0.,
            gaze: [0.; 2],
            pointer: [0.; 4],
            facing: [1., 0., 0., 0., 1., 0., 0., 0., 1.],
        }
    }
}

/// What is painted behind the orb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// Which of the 10, as `BuzzAgent` numbers them; 0 is plain.
    pub kind: u8,
    /// In pixels.
    pub width: u32,
    /// In pixels.
    pub height: u32,
    /// Pixels for each unit of its patterns.
    pub scale: f32,
    /// The colors (`0xRRGGBB`) under it, and its two.
    pub surface: u32,
    /// See `surface`.
    pub main: u32,
    /// See `surface`.
    pub reflex: u32,
    /// Strong, as the sample of it, instead of faint and clear in the middle.
    pub sample: bool,
}

/// The side of the picture for a sphere one across: what it gives off is around it.
pub const ROOM: f32 = 1.64;
