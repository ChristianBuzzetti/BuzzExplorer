// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! What the strip at the top of the window says of the computer: how busy it is, its battery,
//! network, Bluetooth, sound and screen, and the music playing. Only the data; each system reads
//! it its own way (`windows/status.rs`).

use std::sync::Arc;

/// What the internet comes through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Network {
    /// Nothing.
    #[default]
    Offline,
    /// A wireless network: its name and how many of 5 bars it has.
    Wireless(String, u8),
    /// A cable, or anything else.
    Wired(String),
}

/// The battery, in percent, and whether it is on the mains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// How full it is.
    pub percent: u8,
    /// The mains are connected.
    pub plugged: bool,
}

/// The sound of the speakers in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    /// How loud.
    pub percent: u8,
    /// Muted, whatever the volume.
    pub muted: bool,
}

/// The computer now. What it doesn't have, or doesn't say, is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// How busy the processor was since the last reading, in percent.
    pub processor: Option<u8>,
    /// How much of the memory is in use, in percent.
    pub memory: Option<u8>,
    /// The battery.
    pub battery: Option<Battery>,
    /// The network.
    pub network: Network,
    /// Bluetooth is on.
    pub bluetooth: Option<bool>,
    /// The speakers.
    pub volume: Option<Volume>,
    /// The built-in screen's brightness, in percent.
    pub brightness: Option<u8>,
    /// What plays, or is paused.
    pub playing: Option<Playing>,
}

/// A song or video some program plays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    /// Its title.
    pub title: String,
    /// Who it is by.
    pub artist: String,
    /// It isn't paused.
    pub on: bool,
    /// Its picture, as the program's file; the same `Arc` while the song is the same.
    pub cover: Option<Arc<Vec<u8>>>,
}

/// What can be asked of the computer from the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Pauses what plays, or goes on with it.
    PlayPause,
    /// The next song.
    Next,
    /// The one before.
    Previous,
    /// Louder or quieter by so many percent.
    Volume(i8),
    /// Mutes the speakers, or no longer.
    Mute,
    /// A brighter or darker screen by so many percent.
    Brightness(i8),
}

impl Ask {
    /// This and `next` as one, when both turn the same thing: a wheel is turned in many steps.
    #[must_use]
    pub const fn with(self, next: Self) -> Option<Self> {
        match (self, next) {
            (Self::Volume(one), Self::Volume(two)) => Some(Self::Volume(one.saturating_add(two))),
            (Self::Brightness(one), Self::Brightness(two)) => {
                Some(Self::Brightness(one.saturating_add(two)))
            }
            _ => None,
        }
    }
}

/// `now` changed by `by`, both in percent.
#[must_use]
pub fn stepped(now: u8, by: i8) -> u8 {
    now.saturating_add_signed(by).min(100)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_step_stays_a_percentage() {
        assert_eq!(super::stepped(98, 5), 100);
        assert_eq!(super::stepped(3, -5), 0);
        assert_eq!(super::stepped(50, -5), 45);
    }

    #[test]
    fn steps_of_one_thing_are_one() {
        use super::Ask;
        assert_eq!(Ask::Volume(4).with(Ask::Volume(4)), Some(Ask::Volume(8)));
        assert_eq!(
            Ask::Volume(120).with(Ask::Volume(120)),
            Some(Ask::Volume(127))
        );
        assert_eq!(Ask::Volume(4).with(Ask::Brightness(4)), None);
        assert_eq!(
            Ask::Mute.with(Ask::Mute),
            None,
            "twice is back where it was"
        );
    }
}
