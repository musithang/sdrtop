// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The time, as the satellites tell it.
//!
//! A broadcast now and then carries a count of frames of 90 ms. It is no
//! date: it counts from a zero that Iridium moves every few years, and says
//! so nowhere in the frame. The zeros are therefore kept here, and a count
//! that comes out before its own zero was in use means there is a newer one:
//! then there is no time, and never a wrong year.
//!
//! **One frame is not believed.** Nothing in it would show a misread count
//! up, so [`AGREE`] of them must say the same.

use std::collections::BTreeMap;

use super::orbit::Orbit;
use crate::geo::ellipsoid::Watcher;

const FRAME_S: f64 = 0.09;
/// Seconds since 1970 of the count's zero, 2025-02-14 18:14:17 UTC, and from
/// when on it was sent, 2026-01-14 18:08.
const ZERO: f64 = 1_739_556_857.0;
const IN_USE: f64 = 1_768_414_080.0;
/// The count knows no leap seconds: those put into UTC since the zero, each
/// by the moment it ended.
const LEAPS: [f64; 0] = [];
/// Where in its frame a broadcast's word is: after the ring calls' own part
/// and four slots for the telephones, and behind its own 64 symbols of tone.
const IN_FRAME_S: f64 =
    0.001 + 0.020_32 + 0.001_24 + 4.0 * (0.008_28 + 0.000_22) + 0.000_02 + 0.002_56;
/// The later of the two slots it can be in, three slots on.
const LATER_S: f64 = 3.0 * (0.008_28 + 0.000_1);
/// The way down from a satellite over the horizon, when it is not known
/// where that one is: 780 to 3 300 km, with room.
const WAY_S: (f64, f64) = (0.008, 0.006);
const LIGHT_KM_S: f64 = 299_792.458;
/// Frames that must agree, and how nearly.
pub const AGREE: usize = 3;
const NEAR_S: f64 = 0.05;
/// It is never said to be better: what the radio and the cable hold the
/// samples back by is not known.
pub const WITHIN_S: f64 = 0.1;

/// A broadcast that told the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told {
    /// When its word came in, on the night's clock.
    pub t: f64,
    pub count: u32,
    /// It was sent in the later slot.
    pub later: bool,
    pub satellite: u8,
}

/// UTC against the night's clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    /// Seconds since 1970, UTC, at the night clock's zero.
    pub zero: f64,
    pub within_s: f64,
    /// The last frame it is from, and whose that was.
    pub last: f64,
    pub satellite: u8,
    /// Frames that agree on it.
    pub frames: usize,
}

/// The frames agree, on a time before the count's zero was in use: Iridium
/// has moved it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved;

/// Seconds since 1970, UTC, when the frame of this number began.
pub fn utc(count: u32) -> f64 {
    let at = ZERO + f64::from(count) * FRAME_S;
    at - LEAPS.iter().filter(|l| at >= **l).count() as f64
}

/// When a broadcast's word left its satellite, UTC.
pub(super) fn sent(count: u32, later: bool) -> f64 {
    utc(count) + IN_FRAME_S + if later { LATER_S } else { 0.0 }
}

/// What the frames agree on, the most of them there are. The way down is
/// taken off by the satellite's orbit where that and the place are known.
pub fn clock(
    told: &[Told],
    orbits: &BTreeMap<u8, Orbit>,
    place: Option<(f64, f64)>,
) -> Option<Result<Clock, Moved>> {
    let watcher = place.map(Watcher::new);
    let mut said: Vec<(f64, f64, &Told)> = told
        .iter()
        .map(|f| {
            let (way, doubt) = watcher
                .as_ref()
                .zip(orbits.get(&f.satellite))
                .map_or(WAY_S, |(w, o)| {
                    (w.look(o.at(f.t)).range_km / LIGHT_KM_S, 0.0)
                });
            (sent(f.count, f.later) + way - f.t, doubt, f)
        })
        .collect();
    said.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: &[_] = &[];
    let mut from = 0;
    for to in 0..said.len() {
        while said[to].0 - said[from].0 > NEAR_S {
            from += 1;
        }
        if to + 1 - from > best.len() {
            best = &said[from..=to];
        }
    }
    if best.len() < AGREE {
        return None;
    }
    let middle = best[best.len() / 2];
    let last = best
        .iter()
        .map(|s| s.2)
        .max_by(|a, b| a.t.total_cmp(&b.t))?;
    if middle.0 + last.t < IN_USE {
        return Some(Err(Moved));
    }
    let spread = (best[best.len() - 1].0 - best[0].0) / 2.0;
    Some(Ok(Clock {
        zero: middle.0,
        within_s: (spread + middle.1).max(WITHIN_S),
        last: last.t,
        satellite: last.satellite,
        frames: best.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Fleet, Listener};
    use super::super::{solve, Span, Where};
    use super::*;
    use crate::geo::ellipsoid::Watcher;

    /// 2026-12-17, by the count.
    const COUNT: u32 = 643_975_381;

    fn told(n: u32, t: f64) -> Told {
        Told {
            t,
            count: COUNT + n,
            later: false,
            satellite: 13,
        }
    }

    #[test]
    fn the_zero_is_the_bulletins_to_the_second() {
        // The zero before it, 2014-05-11 14:23:55, and 0xE1000000 frames on,
        // less the leap seconds of 2015 and 2016.
        assert_eq!(
            utc(0),
            1_399_818_235.0 + f64::from(0xE100_0000u32) * 0.09 - 2.0
        );
        assert!(
            (utc(COUNT) - 1_797_514_641.29).abs() < 1e-3,
            "{}",
            utc(COUNT)
        );
    }

    #[test]
    fn one_frame_alone_tells_no_time() {
        let f = |n| told(n, 100.0 + 0.09 * f64::from(n));
        assert_eq!(clock(&[f(0)], &BTreeMap::new(), None), None);
        assert_eq!(clock(&[f(0), f(5)], &BTreeMap::new(), None), None);
        let c = clock(&[f(0), f(5), f(9)], &BTreeMap::new(), None)
            .unwrap()
            .unwrap();
        assert!((c.zero + 100.0 - utc(COUNT) - IN_FRAME_S - 0.008).abs() < 1e-6);
        assert_eq!((c.frames, c.last), (3, f(9).t));
    }

    #[test]
    fn a_count_before_the_switch_says_the_zero_was_moved() {
        let new = |n: u32| Told {
            count: 1000 + n,
            ..told(0, 100.0 + 0.09 * f64::from(n))
        };
        let frames = [new(0), new(1), new(2)];
        assert_eq!(clock(&frames[..2], &BTreeMap::new(), None), None);
        assert_eq!(clock(&frames, &BTreeMap::new(), None), Some(Err(Moved)));
    }

    #[test]
    fn a_misread_count_is_left_out() {
        let mut frames: Vec<Told> = (0..5)
            .map(|n| told(n, 50.0 + 0.09 * f64::from(n)))
            .collect();
        let right = clock(&frames, &BTreeMap::new(), None);
        frames.push(told(1 << 20, 50.5));
        frames.push(told(3, 50.0));
        frames.push(told(77, 50.6));
        assert_eq!(clock(&frames, &BTreeMap::new(), None), right);
    }

    #[test]
    fn it_never_claims_better_than_a_tenth() {
        let frames: Vec<Told> = (0..200)
            .map(|n| told(n, 50.0 + 0.09 * f64::from(n)))
            .collect();
        let c = clock(&frames, &BTreeMap::new(), None).unwrap().unwrap();
        assert_eq!(c.within_s, WITHIN_S);
    }

    #[test]
    fn the_way_from_the_satellite_is_taken_off() {
        let fleet = Fleet::new(6);
        let place = (47.497, 19.04);
        let l = Listener {
            fleet: &fleet,
            place,
            crystal: |_| 1.0,
            open: |_, _| 0.9,
            seed: 2,
        };
        let end = 1800.0;
        let s = solve(&l.calls(0.0, end), &[Span { from: 0.0, to: end }]);
        let Where::Found(p) = &s.place else {
            panic!("a place")
        };
        let watcher = Watcher::new(place);
        let zero = 1.8e9;
        // From whoever is up, near and far.
        let at = [end - 600.0, end - 300.0, end];
        let frames: Vec<Told> = at
            .iter()
            .flat_map(|t| s.orbits.keys().map(move |n| (*t, n)))
            .filter_map(|(t, n)| {
                let seen = watcher.look(fleet.at(usize::from(*n) - 2, t));
                let count = ((zero + t - ZERO) / FRAME_S) as u32;
                (seen.elevation_deg > 0.0).then(|| Told {
                    t: sent(count, true) + seen.range_km / LIGHT_KM_S - zero,
                    count,
                    later: true,
                    satellite: *n,
                })
            })
            .collect();
        assert!(frames.len() > AGREE, "{}", frames.len());
        let c = clock(&frames, &s.orbits, Some(p.at)).unwrap().unwrap();
        assert!((c.zero - zero).abs() < 1e-3, "{}", c.zero - zero);
        let blind = clock(&frames, &BTreeMap::new(), None).unwrap().unwrap();
        assert!((blind.zero - zero).abs() < blind.within_s);
    }
}
