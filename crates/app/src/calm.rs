// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! A window that is moved, resized or maximized has the computer to itself: what moves by itself
//! in it (Boberto, the logo, the song's bars, the orb) and the readers in the background wait
//! until its bounds have been still for a moment.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long after the last change everything goes on.
const STILL: Duration = Duration::from_millis(350);

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Milliseconds after [`START`] at which it is calm again.
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    u64::try_from(START.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// A window has other bounds.
pub(crate) fn window_changed() {
    let still = u64::try_from(STILL.as_millis()).unwrap_or(0);
    UNTIL.store(now().saturating_add(still), Ordering::Relaxed);
}

/// How long to wait yet, while a window is changing. Never in the tests: their windows change all
/// the time, side by side.
pub(crate) fn wait() -> Option<Duration> {
    if cfg!(test) {
        return None;
    }
    left(UNTIL.load(Ordering::Relaxed), now())
}

fn left(until: u64, now: u64) -> Option<Duration> {
    let left = until.saturating_sub(now);
    (left > 0).then(|| Duration::from_millis(left))
}

/// The pace of a reader that goes over a whole disk: it rests a third of the time, which is also
/// what the antivirus gets for looking at all it touches.
pub(crate) struct Pace {
    since: Instant,
}

const WORKS: Duration = Duration::from_millis(40);
const RESTS: Duration = Duration::from_millis(20);

impl Pace {
    pub(crate) fn new() -> Self {
        Self {
            since: Instant::now(),
        }
    }

    /// Between two folders. Background thread.
    pub(crate) fn step(&mut self) {
        if cfg!(test) {
            return;
        }
        while let Some(left) = wait() {
            std::thread::sleep(left);
        }
        if self.since.elapsed() >= WORKS {
            std::thread::sleep(RESTS);
            self.since = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_calm_again_after_a_moment() {
        assert_eq!(left(500, 200), Some(Duration::from_millis(300)));
        assert_eq!(left(500, 500), None);
        assert_eq!(left(0, 900), None);
    }
}
