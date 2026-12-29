// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Windows' readings for the strip at the top of the window ([`crate::status`]). All of it on the
//! one thread that owns the [`Reader`]: some of the calls ask other programs and wait for them.

use std::sync::Arc;

use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Foundation::{CloseHandle, FILETIME, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Globalization::{
    ENUM_DATE_FORMATS_FLAGS, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{PCWSTR, w};

use arke_core::wide;

use crate::status::{Ask, Battery, Network, Playing, Status, Volume, stepped};

/// `IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS` and `IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS`.
const QUERY_BRIGHTNESS: u32 = 0x0023_0498;
const SET_BRIGHTNESS: u32 = 0x0023_049C;
/// `DISPLAYPOLICY_BOTH`: on the mains and on the battery.
const BOTH: u8 = 3;
/// Covers larger than this aren't read.
const COVER_MOST: u64 = 8 * 1024 * 1024;
/// Bluetooth is asked for once in so many readings: the answer comes from another process.
const BLUETOOTH_EVERY: u32 = 5;

/// A song's title and artist, and its picture.
type Cover = (String, String, Option<Arc<Vec<u8>>>);

/// Reads the computer's state, for as long as it lives on its thread.
#[derive(Default)]
pub struct Reader {
    com: bool,
    /// The processor's idle and whole time as of the last reading.
    times: Option<(u64, u64)>,
    sessions: Option<Sessions>,
    /// The song the cover was read for.
    cover: Option<Cover>,
    bluetooth: Option<bool>,
    turn: u32,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.sessions = None;
        if self.com {
            // SAFETY: Pairs the CoInitializeEx of `new`, on the same thread (it isn't Send).
            unsafe { CoUninitialize() };
        }
    }
}

const fn ticks(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

/// How busy the processor was between two readings of its idle and whole time.
fn busy(before: (u64, u64), now: (u64, u64)) -> Option<u8> {
    let whole = now.1.checked_sub(before.1).filter(|whole| *whole > 0)?;
    let idle = now.0.saturating_sub(before.0).min(whole);
    u8::try_from((whole - idle) * 100 / whole).ok()
}

impl Reader {
    /// On the thread it will be used on.
    #[must_use]
    pub fn new() -> Self {
        // SAFETY: Paired with CoUninitialize when it is dropped, only if it succeeded.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let mut reader = Self::default();
        reader.com = com;
        reader
    }

    /// Everything, as it is now.
    pub fn read(&mut self) -> Status {
        if self.turn.is_multiple_of(BLUETOOTH_EVERY) {
            self.bluetooth = bluetooth();
        }
        self.turn = self.turn.wrapping_add(1);
        Status {
            processor: self.processor(),
            memory: memory(),
            battery: battery(),
            network: network(),
            bluetooth: self.bluetooth,
            volume: volume(),
            brightness: brightness().map(|now| now[1]),
            playing: self.playing(),
        }
    }

    /// `status` with only what `ask` changed read again. All the rest waits for its turn: how busy
    /// the processor is says nothing over the few milliseconds since the last step of a wheel (it
    /// came out near 100 %), and the rest is many times the work.
    pub fn read_after(&mut self, ask: Ask, status: &mut Status) {
        match ask {
            Ask::Volume(_) | Ask::Mute => status.volume = volume(),
            Ask::Brightness(_) => status.brightness = brightness().map(|now| now[1]),
            Ask::PlayPause | Ask::Next | Ask::Previous => status.playing = self.playing(),
        }
    }

    /// Does what the strip was told to; what can't be done is logged.
    pub fn ask(&mut self, ask: Ask) {
        let done = match ask {
            Ask::Volume(by) => change_volume(by),
            Ask::Mute => mute(),
            Ask::Brightness(by) => {
                change_brightness(by);
                Ok(())
            }
            Ask::PlayPause => self.session().map_or(Ok(()), |s| {
                s.TryTogglePlayPauseAsync().and_then(|a| a.join()).map(drop)
            }),
            Ask::Next => self.session().map_or(Ok(()), |s| {
                s.TrySkipNextAsync().and_then(|a| a.join()).map(drop)
            }),
            Ask::Previous => self.session().map_or(Ok(()), |s| {
                s.TrySkipPreviousAsync().and_then(|a| a.join()).map(drop)
            }),
        };
        if let Err(err) = done {
            log::info!("status strip: {ask:?} failed: {err}");
        }
    }

    fn processor(&mut self) -> Option<u8> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: The three are written before it returns.
        unsafe {
            GetSystemTimes(
                Some(&raw mut idle),
                Some(&raw mut kernel),
                Some(&raw mut user),
            )
        }
        .ok()?;
        // The kernel's time has the idle time in it.
        let now = (ticks(idle), ticks(kernel) + ticks(user));
        let before = self.times.replace(now)?;
        busy(before, now)
    }

    fn session(&mut self) -> Option<Session> {
        if self.sessions.is_none() {
            self.sessions = Sessions::RequestAsync().and_then(|a| a.join()).ok();
        }
        self.sessions.as_ref()?.GetCurrentSession().ok()
    }

    fn playing(&mut self) -> Option<Playing> {
        let session = self.session()?;
        let on = match session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? {
            Playback::Playing => true,
            Playback::Paused => false,
            _ => return None,
        };
        let about = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = about.Title().ok()?.to_string_lossy();
        if title.is_empty() {
            return None;
        }
        let artist = about
            .Artist()
            .map_or_else(|_| String::new(), |a| a.to_string_lossy());
        let known = self
            .cover
            .as_ref()
            .filter(|(t, a, cover)| *t == title && *a == artist && cover.is_some());
        let cover = if let Some((_, _, cover)) = known {
            cover.clone()
        } else {
            let cover = about.Thumbnail().ok().and_then(|at| picture(&at).ok()?);
            self.cover = Some((title.clone(), artist.clone(), cover.clone()));
            cover
        };
        Some(Playing {
            title,
            artist,
            on,
            cover,
        })
    }
}

/// The bytes of a cover; `None` for one too large.
fn picture(at: &IRandomAccessStreamReference) -> windows::core::Result<Option<Arc<Vec<u8>>>> {
    let stream = at.OpenReadAsync()?.join()?;
    let size = stream.Size()?;
    let Some(len) = u32::try_from(size)
        .ok()
        .filter(|_| size > 0 && size <= COVER_MOST)
    else {
        return Ok(None);
    };
    let reader = DataReader::CreateDataReader(&stream)?;
    let loaded = reader.LoadAsync(len)?.join()?;
    let mut bytes = vec![0; loaded as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Some(Arc::new(bytes)))
}

fn memory() -> Option<u8> {
    let mut now = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `now` has its size set and is written before it returns.
    unsafe { GlobalMemoryStatusEx(&raw mut now) }.ok()?;
    u8::try_from(now.dwMemoryLoad).ok()
}

fn battery() -> Option<Battery> {
    /// `BatteryFlag`: no battery.
    const NONE: u8 = 128;
    let mut now = SYSTEM_POWER_STATUS::default();
    // SAFETY: `now` is written before it returns.
    unsafe { GetSystemPowerStatus(&raw mut now) }.ok()?;
    // 255 is "unknown", in both.
    let there = now.BatteryFlag != 255 && now.BatteryFlag & NONE == 0;
    (there && now.BatteryLifePercent <= 100).then_some(Battery {
        percent: now.BatteryLifePercent,
        plugged: now.ACLineStatus == 1,
    })
}

fn network() -> Network {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Network::Offline;
    };
    let name = profile
        .ProfileName()
        .map_or_else(|_| String::new(), |name| name.to_string_lossy());
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        let bars = profile.GetSignalBars().and_then(|bars| bars.Value());
        Network::Wireless(name, bars.unwrap_or(0))
    } else {
        Network::Wired(name)
    }
}

fn bluetooth() -> Option<bool> {
    let radios = Radio::GetRadiosAsync().ok()?.join().ok()?;
    let mut on = None;
    for radio in &radios {
        if radio.Kind() == Ok(RadioKind::Bluetooth) {
            on = Some(on == Some(true) || radio.State() == Ok(RadioState::On));
        }
    }
    on
}

fn speakers() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: COM is initialized on this thread by `Reader::new`.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
    // SAFETY: A call on a live interface.
    let device = unsafe { devices.GetDefaultAudioEndpoint(eRender, eMultimedia) }?;
    // SAFETY: A call on a live interface; it takes no parameters of its own.
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

fn percent(part: f32) -> u8 {
    (part.clamp(0., 1.) * 100.).round() as u8
}

fn volume() -> Option<Volume> {
    let speakers = speakers().ok()?;
    // SAFETY: A call on a live interface.
    let loud = unsafe { speakers.GetMasterVolumeLevelScalar() }.ok()?;
    // SAFETY: A call on a live interface.
    let muted = unsafe { speakers.GetMute() }.ok()?.as_bool();
    Some(Volume {
        percent: percent(loud),
        muted,
    })
}

fn change_volume(by: i8) -> windows::core::Result<()> {
    let speakers = speakers()?;
    // SAFETY: A call on a live interface.
    let now = percent(unsafe { speakers.GetMasterVolumeLevelScalar() }?);
    let next = f32::from(stepped(now, by)) / 100.;
    // SAFETY: A call on a live interface; no context for its listeners.
    unsafe { speakers.SetMasterVolumeLevelScalar(next, std::ptr::null()) }?;
    if by > 0 {
        // SAFETY: As above.
        unsafe { speakers.SetMute(false, std::ptr::null()) }?;
    }
    Ok(())
}

fn mute() -> windows::core::Result<()> {
    let speakers = speakers()?;
    // SAFETY: A call on a live interface.
    let muted = unsafe { speakers.GetMute() }?.as_bool();
    // SAFETY: A call on a live interface; no context for its listeners.
    unsafe { speakers.SetMute(!muted, std::ptr::null()) }
}

/// Sends `code` to the built-in screen with `given`, for `answer`. `None` when there is no such
/// screen, or it doesn't do that.
fn screen(code: u32, given: Option<[u8; 3]>, answer: &mut [u8; 3]) -> Option<()> {
    // SAFETY: The name is a constant, NUL-terminated; the handle is closed below.
    let lcd = unsafe {
        CreateFileW(
            w!(r"\\.\LCD"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .ok()?;
    let mut read = 0;
    let (from, from_len) = given
        .as_ref()
        .map_or((None, 0), |g| (Some(g.as_ptr().cast()), 3));
    let to = given.is_none().then_some(answer.as_mut_ptr().cast());
    // SAFETY: `lcd` is open; both buffers are three bytes, as DISPLAY_BRIGHTNESS is, and outlive
    // the call.
    let done = unsafe {
        DeviceIoControl(
            lcd,
            code,
            from,
            from_len,
            to,
            if to.is_some() { 3 } else { 0 },
            Some(&raw mut read),
            None,
        )
    };
    // SAFETY: Opened above and not used after this.
    if let Err(err) = unsafe { CloseHandle(lcd) } {
        log::debug!("closing the screen failed: {err}");
    }
    done.ok()
}

/// The screen's `DISPLAY_BRIGHTNESS`: which of the two is in use, on the mains, on the battery.
/// The one in use comes second.
fn brightness() -> Option<[u8; 3]> {
    let mut now = [0; 3];
    screen(QUERY_BRIGHTNESS, None, &mut now)?;
    let [which, mains, own] = now;
    Some([which, if which == 2 { own } else { mains }, own])
}

fn change_brightness(by: i8) {
    let Some([_, now, _]) = brightness() else {
        return;
    };
    let next = stepped(now, by);
    if screen(SET_BRIGHTNESS, Some([BOTH, next, next]), &mut [0; 3]).is_none() {
        log::info!("the screen's brightness could not be changed");
    }
}

/// Today and the time now, as short as fit a strip, in the language `locale` ("es").
#[must_use]
pub fn clock(locale: &str) -> (String, String) {
    let locale = wide(locale);
    let name = PCWSTR(locale.as_ptr());
    let mut text = [0_u16; 80];
    // SAFETY: The names and the format are NUL-terminated and outlive the call; `text` is written
    // no further than its length.
    let len = unsafe {
        GetDateFormatEx(
            name,
            ENUM_DATE_FORMATS_FLAGS(0),
            None,
            w!("ddd d MMM"),
            Some(&mut text),
            PCWSTR::null(),
        )
    };
    let date = said(&text, len);
    // SAFETY: As above; no format is the user's own.
    let len =
        unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, None, Some(&mut text)) };
    (date, said(&text, len))
}

/// The text of `len` units, the NUL at its end among them.
fn said(text: &[u16], len: i32) -> String {
    let len = usize::try_from(len).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(text.get(..len).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processor_is_as_busy_as_it_was_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), Some(25));
        assert_eq!(busy((50, 100), (50, 200)), Some(100));
        assert_eq!(busy((0, 100), (0, 100)), None);
    }

    #[test]
    fn the_clock_says_something() {
        let (date, time) = clock("es");
        assert!(!date.is_empty() && !time.is_empty());
        assert!(!date.contains('\0') && !time.contains('\0'));
    }

    #[test]
    fn the_computer_can_be_read() {
        let now = Reader::new().read();
        assert!(now.memory.is_some_and(|m| m > 0 && m <= 100));
        assert_eq!(now.processor, None, "nothing to compare with yet");
    }
}
