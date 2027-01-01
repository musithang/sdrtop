// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Castaway: what a radio can find out from Iridium's ring calls alone. The
//! decoder (`monas_iridium`) is named here, and the working out done.
//!
//! - [`Orbit`]: where a satellite was at any moment, from what it said.
//! - [`Place`]: where the radio is, and how wrong its crystal is.
//! - [`Sky`]: what it hears by direction, and so which way it looks.
//! - [`Beams`]: where a satellite's 48 beams lie under it.
//! - [`forecast`]: a pass said beforehand, and how late it came.
//!
//! - [`worker`]: the thread that listens, and the one that works it out.
//!
//! All but the last are pure functions of the calls: no clock, no thread, no
//! lock. All of a night
//! is worked out again each time, so nothing depends on what an earlier
//! answer was.
//!
//! No list of orbits is read from anywhere. What is taken for granted is how
//! the fleet as a whole is built: its height, its tilt and its period.

pub mod beams;
mod channel;
mod ears;
mod fit;
pub mod forecast;
mod orbit;
mod place;
pub mod rhythm;
pub mod sky;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
pub mod time;
pub mod worker;

use std::collections::BTreeMap;

pub use beams::Beams;
pub use forecast::{Forecast, Late};
pub use monas_iridium::*;
pub use orbit::Orbit;
pub(crate) use orbit::PASS_S;
pub use place::{Hour, Place, LEAST_KM};
pub use sky::{Facing, Sky};

use crate::geo::ellipsoid::{self, length, less, Km};

/// The layout section its screens are in, and its mode's.
pub const SECTION: &str = "castaway";

/// A ring call, as the working out takes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    /// Seconds, on one clock for all of them.
    pub t: f64,
    pub satellite: u8,
    pub beam: u8,
    /// The place it gave, km from the Earth's centre.
    pub km: Km,
    /// Whose place that is.
    pub position: Position,
    /// Hertz over the channel's own frequency, as the radio read it.
    pub offset_hz: f64,
    /// A symbol's energy over the noise in one hertz, dB. A recording made by
    /// others may not say.
    pub level_db: Option<f32>,
    /// What else the call says; the same of a recording.
    pub beacon: Option<Beacon>,
}

/// What a ring call says of the beam's own two channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beacon {
    /// Steps of 90 ms until this beam is called again.
    pub interval: u8,
    /// The broadcast channel's slot, 0 or 1, and its sub-band.
    pub slot: u8,
    pub sub_band: u8,
}

impl Beacon {
    pub fn again_in_s(&self) -> f64 {
        f64::from(self.interval) * 0.09
    }
}

impl Call {
    /// `tuned_hz` is what the middle of the receiver's band was tuned to.
    pub fn new(heard: &Heard, t: f64, tuned_hz: f64) -> Self {
        Self {
            t,
            satellite: heard.call.satellite,
            beam: heard.call.beam,
            km: heard.call.xyz.map(|v| v as f64 * 4.0),
            position: heard.call.position(),
            offset_hz: tuned_hz + heard.evidence.offset_hz - RING_CHANNEL_HZ,
            level_db: Some(heard.evidence.es_n0_db),
            beacon: Some(Beacon {
                interval: heard.call.interval,
                slot: u8::from(heard.call.slot),
                sub_band: heard.call.broadcast_sub_band,
            }),
        }
    }
}

/// A stretch the radio listened through with nothing lost, on the calls'
/// clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

/// Where the radio is, as far as it is known.
#[derive(Clone, Debug, PartialEq)]
pub enum Where {
    /// No call has given a place on the ground.
    Unknown,
    /// Too few passes to work out more: under a beam somebody heard.
    Under {
        satellite: u8,
        beam: u8,
        at: (f64, f64),
        within_km: f64,
    },
    Found(Place),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    pub place: Where,
    /// By Iridium's number for the satellite.
    pub orbits: BTreeMap<u8, Orbit>,
    /// With the place, and only with it.
    pub sky: Option<Sky>,
    /// One picture for all of them.
    pub beams: Beams,
    /// Separate passes heard, of all satellites.
    pub passes: usize,
    /// Bursts that could not be read, by the satellite they came from. They
    /// count for the place and the sky.
    pub words: BTreeMap<u8, Vec<rhythm::Word>>,
    /// Calls that were another satellite's: the one they named, and when.
    pub misread: Vec<(u8, f64)>,
    /// Calls that do not fit the satellite they name, those included.
    pub odd: usize,
    /// Calls of satellites not heard enough yet to have an orbit.
    pub waiting: usize,
}

impl Solution {
    /// The next pass of every satellite with an orbit, as said at `t`.
    pub fn foretell(&self, t: f64) -> Vec<Forecast> {
        let Where::Found(place) = &self.place else {
            return Vec::new();
        };
        self.orbits
            .iter()
            .filter_map(|(n, orbit)| Forecast::new(*n, orbit, place, t))
            .collect()
    }
}

/// Passes a place is worked out from.
pub const PASSES: usize = 3;
/// How far from the middle of a beam it can be heard, as a rule.
const BEAM_KM: f64 = 200.0;
/// How far the ground a satellite calls down to may be from it.
const SIGHT_KM: f64 = 3300.0;

/// Work it all out from `calls`, by time, heard while `listened`.
pub fn solve(calls: &[Call], listened: &[Span]) -> Solution {
    solve_with(calls, &[], listened)
}

/// The same with bursts that were found and could not be read.
pub fn solve_with(calls: &[Call], words: &[rhythm::Word], listened: &[Span]) -> Solution {
    let rhythm::Sorted {
        calls,
        misread,
        words,
    } = rhythm::sort(calls, words);
    let calls = &calls[..];
    let mut by_satellite: BTreeMap<u8, Vec<Call>> = BTreeMap::new();
    for c in calls {
        by_satellite.entry(c.satellite).or_default().push(*c);
    }
    let (mut passes, mut waiting) = (0, 0);
    let mut orbits = BTreeMap::new();
    let mut good: Vec<Call> = Vec::with_capacity(calls.len());
    for (n, calls) in &by_satellite {
        let said: Vec<(f64, Km)> = calls
            .iter()
            .filter(|c| c.position == Position::Satellite)
            .map(|c| (c.t, c.km))
            .collect();
        let Some(orbit) = Orbit::fit(&said) else {
            waiting += calls.len();
            continue;
        };
        let from = good.len();
        good.extend(calls.iter().filter(|c| {
            let off = length(less(c.km, orbit.at(c.t)));
            off < match c.position {
                Position::Satellite => orbit::ASTRAY_KM,
                Position::Ground => SIGHT_KM,
            }
        }));
        let t: Vec<f64> = good[from..].iter().map(|c| c.t).collect();
        passes += orbit::passes(&t).filter(|p| p.len() > 1).count();
        orbits.insert(*n, orbit);
    }
    let under = under(if good.is_empty() { calls } else { &good });
    let place = under
        .as_ref()
        .filter(|_| passes >= PASSES)
        .and_then(|(_, middle)| {
            let read = good.iter().map(|c| (c.satellite, c.t, c.offset_hz));
            let unread = words
                .iter()
                .flat_map(|(n, w)| w.iter().map(|w| (*n, w.t, w.offset_hz)));
            let readings: Vec<place::Reading> = read
                .chain(unread)
                .filter_map(|(satellite, t, offset_hz)| {
                    let orbit = orbits.get(&satellite)?;
                    Some(place::Reading {
                        t,
                        at: orbit.at(t),
                        velocity: orbit.velocity(t),
                        offset_hz,
                    })
                })
                .collect();
            place::solve(&readings, *middle)
        });
    let sky = place.as_ref().map(|p| {
        let mut heard: BTreeMap<u8, Vec<f64>> = BTreeMap::new();
        for c in &good {
            heard.entry(c.satellite).or_default().push(c.t);
        }
        for (n, words) in &words {
            heard
                .entry(*n)
                .or_default()
                .extend(words.iter().map(|w| w.t));
        }
        Sky::over(p.at, &orbits, &heard, listened)
    });
    Solution {
        place: match (place, under) {
            (Some(p), _) => Where::Found(p),
            (None, Some((under, _))) => under,
            (None, None) => Where::Unknown,
        },
        beams: Beams::learn(&good, &orbits),
        orbits,
        sky,
        passes,
        odd: calls.len() - good.len() - waiting + misread.len(),
        waiting,
        words,
        misread,
    }
}

/// The beam heard most, and the middle of all the ground called.
fn under(calls: &[Call]) -> Option<(Where, Km)> {
    let mut beams: BTreeMap<(u8, u8), (usize, Km)> = BTreeMap::new();
    let mut middle = [0.0; 3];
    for c in calls.iter().filter(|c| c.position == Position::Ground) {
        let beam = beams.entry((c.satellite, c.beam)).or_default();
        beam.0 += 1;
        for i in 0..3 {
            beam.1[i] += c.km[i];
            middle[i] += c.km[i];
        }
    }
    let ((satellite, beam), (_, km)) = beams.into_iter().max_by_key(|b| b.1 .0)?;
    // On the ground, whatever the sum's length.
    let down = |p: Km| {
        let r = length(p).max(1.0);
        p.map(|v| v / r * 6371.0)
    };
    Some((
        Where::Under {
            satellite,
            beam,
            at: ellipsoid::place(down(km)),
            within_km: BEAM_KM,
        },
        down(middle),
    ))
}
