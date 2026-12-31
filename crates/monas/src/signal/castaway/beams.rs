// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The 48 beams a satellite calls down, where they lie under it, learnt from
//! the ground each call names.
//!
//! All the satellites carry the same beams, so every one teaches the one
//! picture. It turns with the way a satellite flies **among the stars**, not
//! over the ground, which the Earth turns away from under it: by the way over
//! the ground, those flying north and those flying south would give two
//! pictures, 165 km apart.
//!
//! **The beam heard is not the beam one is under.** Strong ones come in from
//! their sides, and the one heard was the nearest in one call of four.

use std::collections::BTreeMap;

use super::{Call, Orbit, Position};
use crate::geo::ellipsoid::{cross, dot, length, less, Km};

pub const BEAMS: usize = 48;
/// Calls that make a beam known.
const CALLS: usize = 3;
const EARTH_KM: f64 = 6371.0;

/// The middle of a beam on the ground, from the point under the satellite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Middle {
    /// The way it flies.
    pub ahead_km: f64,
    pub right_km: f64,
    /// Calls it is from.
    pub calls: usize,
}

/// By the beam's number, the first at 0. `None` while too few named it.
#[derive(Clone, Debug, PartialEq)]
pub struct Beams(pub [Option<Middle>; BEAMS]);

impl Default for Beams {
    fn default() -> Self {
        Self([None; BEAMS])
    }
}

/// How far ahead of a satellite at `at`, flying `way`, a point of the ground
/// lies, and how far to its right, km along the ground.
pub fn seen_from(at: Km, way: Km, ground: Km) -> (f64, f64) {
    let unit = |v: Km| {
        let r = length(v).max(1e-9);
        v.map(|x| x / r)
    };
    let up = unit(at);
    let level = dot(way, up);
    let ahead = unit(less(way, up.map(|v| v * level)));
    let right = cross(ahead, up);
    let along = |v: Km| dot(ground, v).atan2(dot(ground, up)) * EARTH_KM;
    (along(ahead), along(right))
}

impl Beams {
    /// From calls of satellites with an orbit.
    pub(super) fn learn(calls: &[Call], orbits: &BTreeMap<u8, Orbit>) -> Self {
        let mut named: Vec<(Vec<f64>, Vec<f64>)> = vec![Default::default(); BEAMS];
        for c in calls.iter().filter(|c| c.position == Position::Ground) {
            let beam = usize::from(c.beam).wrapping_sub(1);
            let (Some(orbit), Some(seen)) = (orbits.get(&c.satellite), named.get_mut(beam)) else {
                continue;
            };
            let (ahead, right) = seen_from(orbit.at(c.t), orbit.way(c.t), c.km);
            seen.0.push(ahead);
            seen.1.push(right);
        }
        let mut out = Self::default();
        for (middle, (ahead, right)) in out.0.iter_mut().zip(named) {
            let calls = ahead.len();
            if calls < CALLS {
                continue;
            }
            *middle = super::fit::median(ahead)
                .zip(super::fit::median(right))
                .map(|(ahead_km, right_km)| Middle {
                    ahead_km,
                    right_km,
                    calls,
                });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{layout, Fleet, Listener};
    use super::super::{solve, Span};
    use super::*;

    fn night(hours: f64) -> (Vec<Call>, super::super::Solution) {
        let fleet = Fleet::new(5);
        let l = Listener {
            fleet: &fleet,
            place: (47.497, 19.04),
            crystal: |_| 0.4,
            open: |_, _| 0.7,
            seed: 3,
        };
        let to = hours * 3600.0;
        let calls = l.calls(0.0, to);
        let solution = solve(&calls, &[Span { from: 0.0, to }]);
        (calls, solution)
    }

    /// How far each known beam lies from where it was made up, km.
    fn off(b: &Beams) -> Vec<f64> {
        (1..)
            .zip(b.0)
            .filter_map(|(n, m)| {
                let (m, real) = (m?, layout(n));
                Some((m.ahead_km - real.0).hypot(m.right_km - real.1))
            })
            .collect()
    }

    #[test]
    fn the_beams_come_back_from_the_calls() {
        let off = off(&night(6.0).1.beams);
        assert!(off.len() > 40, "{}", off.len());
        assert!(off.iter().all(|d| *d < 60.0), "{off:?}");
    }

    /// By the way over the ground these two would lie 165 km apart. They pass
    /// a place half a day from each other.
    #[test]
    fn north_and_southbound_teach_one_picture() {
        let (calls, s) = night(14.0);
        let bound = |north: bool| {
            let some: Vec<Call> = calls
                .iter()
                .filter(|c| {
                    let orbit = s.orbits.get(&c.satellite);
                    orbit.is_some_and(|o| (o.velocity(c.t)[2] > 0.0) == north)
                })
                .copied()
                .collect();
            Beams::learn(&some, &s.orbits)
        };
        let (north, south) = (bound(true), bound(false));
        let apart: Vec<f64> = north
            .0
            .iter()
            .zip(south.0)
            .filter_map(|(a, b)| {
                let (a, b) = ((*a)?, b?);
                Some((a.ahead_km - b.ahead_km).hypot(a.right_km - b.right_km))
            })
            .collect();
        assert!(apart.len() > 15, "{}", apart.len());
        let usual = super::super::fit::median(apart).unwrap();
        assert!(usual < 40.0, "{usual}");
    }

    #[test]
    fn a_beam_of_two_calls_is_not_known() {
        let (calls, s) = night(1.0);
        let named = calls.iter().find(|c| c.position == Position::Ground);
        let one = *named.unwrap();
        let known = |n: usize| {
            let beams = Beams::learn(&vec![one; n], &s.orbits);
            beams.0[usize::from(one.beam) - 1]
        };
        assert_eq!(known(2), None);
        assert_eq!(known(3).unwrap().calls, 3);
    }
}
