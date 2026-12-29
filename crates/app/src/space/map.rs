// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! Where the blocks of the Space page's map go: each as large as its share of the whole, and as
//! close to a square as they fit ("Squarified Treemaps", Bruls, Huizing and van Wijk, 2000).

/// A block's place, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
}

impl Place {
    /// What is left `edge` inside on every side, under a heading `top` high.
    pub(super) fn inside(self, edge: f32, top: f32) -> Self {
        Self {
            x: self.x + edge,
            y: self.y + top.max(edge),
            w: (self.w - edge * 2.).max(0.),
            h: (self.h - edge - top.max(edge)).max(0.),
        }
    }
}

/// How far from a square the worst block of a row is: `sum`, `least` and `most` of its areas
/// along a side `side` long.
fn worst(sum: f32, least: f32, most: f32, side: f32) -> f32 {
    let (row, side) = (sum * sum, side * side);
    (side * most / row).max(row / (side * least))
}

/// The places of `sizes` (biggest first) in `room`, which they fill in proportion. It ends where
/// the blocks get smaller than `least` square pixels: those that follow have none.
#[expect(
    clippy::cast_precision_loss,
    reason = "a place on the screen needs few digits"
)]
pub(super) fn places(sizes: &[u64], room: Place, least: f32) -> Vec<Place> {
    let whole: f64 = sizes.iter().map(|size| *size as f64).sum();
    let (mut free, mut out) = (room, Vec::new());
    if whole <= 0. || room.w <= 0. || room.h <= 0. {
        return out;
    }
    let scale = f64::from(room.w) * f64::from(room.h) / whole;
    #[expect(clippy::cast_possible_truncation, reason = "as above")]
    let areas: Vec<f32> = sizes
        .iter()
        .map(|size| (*size as f64 * scale) as f32)
        .take_while(|area| *area >= least)
        .collect();
    let mut from = 0;
    while from < areas.len() {
        // A row along the shorter side, for as long as one more makes its blocks squarer.
        let side = free.w.min(free.h);
        if side <= 0. {
            break;
        }
        let (mut sum, mut to) = (areas[from], from + 1);
        while let Some(&next) = areas.get(to) {
            let now = worst(sum, areas[to - 1], areas[from], side);
            if worst(sum + next, next, areas[from], side) > now {
                break;
            }
            sum += next;
            to += 1;
        }
        let deep = sum / side;
        let mut along = 0.;
        for area in &areas[from..to] {
            let long = area / deep;
            out.push(if free.w >= free.h {
                Place {
                    x: free.x,
                    y: free.y + along,
                    w: deep,
                    h: long,
                }
            } else {
                Place {
                    x: free.x + along,
                    y: free.y,
                    w: long,
                    h: deep,
                }
            });
            along += long;
        }
        if free.w >= free.h {
            free.x += deep;
            free.w = (free.w - deep).max(0.);
        } else {
            free.y += deep;
            free.h = (free.h - deep).max(0.);
        }
        from = to;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Place = Place {
        x: 10.,
        y: 20.,
        w: 600.,
        h: 300.,
    };

    #[test]
    fn blocks_are_as_large_as_their_share_and_stay_inside() {
        let sizes = [600, 600, 400, 300, 200, 200, 100];
        let found = places(&sizes, ROOM, 0.);
        assert_eq!(found.len(), sizes.len());
        for (place, size) in found.iter().zip(sizes) {
            let area = 600. * 300. * f32::from(u16::try_from(size).unwrap()) / 2400.;
            assert!((place.w * place.h - area).abs() < 1., "{place:?}");
            assert!(place.x >= 9.99 && place.x + place.w <= 610.01, "{place:?}");
            assert!(place.y >= 19.99 && place.y + place.h <= 320.01, "{place:?}");
            assert!((0.2..5.).contains(&(place.w / place.h)), "{place:?}");
        }
        for (ix, a) in found.iter().enumerate() {
            for b in &found[ix + 1..] {
                let apart = a.x + a.w <= b.x + 0.01
                    || b.x + b.w <= a.x + 0.01
                    || a.y + a.h <= b.y + 0.01
                    || b.y + b.h <= a.y + 0.01;
                assert!(apart, "{a:?} is over {b:?}");
            }
        }
    }

    #[test]
    fn what_is_too_small_or_has_no_room_has_no_block() {
        assert_eq!(places(&[1_000_000, 1], ROOM, 40.).len(), 1);
        assert!(places(&[], ROOM, 0.).is_empty());
        assert!(places(&[0, 0], ROOM, 0.).is_empty());
        assert!(places(&[5], Place { w: 0., ..ROOM }, 0.).is_empty());
    }
}
