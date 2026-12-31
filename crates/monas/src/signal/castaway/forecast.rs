// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A satellite's next pass said beforehand, and held against what came.
//!
//! A curve drawn through the calls of a pass agrees with them and proves
//! nothing. One worked out before the satellite rose, from its earlier passes
//! and the place and crystal of the time, can be wrong. So a forecast says
//! when it was made and is not touched again once the satellite is up; how
//! much later than it the calls come is read off with [`late`].

use super::fit::{median, robust};
use super::place::slide;
use super::{Call, Orbit, Place, RING_CHANNEL_HZ};
use crate::geo::ellipsoid::{point, Seen, Watcher};

/// How far ahead a next pass is looked for. A satellite passes two or three
/// times running and is then gone for some ten hours.
pub const AHEAD_S: f64 = 14.0 * 3600.0;
/// Between two looks for a satellite over the horizon: one that is up for
/// less may be missed, and gets no higher than a degree.
const LOOK_S: f64 = 60.0;
/// Between two points of a forecast.
const STEP_S: f64 = 5.0;
/// A forecast goes on this long either side, so a late satellite's calls
/// still lie on it.
const MARGIN_S: f64 = 60.0;
/// Longer than any pass.
const LONGEST_S: f64 = 1800.0;
/// Calls before a pass can be said to be late.
const CALLS: usize = 8;
/// Hertz a call is off as a rule.
const SCALE_HZ: f64 = 100.0;
/// No lateness less sure than this is said.
const UNSURE_S: f64 = 1.0;

/// A pass over the horizon, by an orbit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub rise: f64,
    pub set: f64,
    /// When it is highest, and where it then is.
    pub top: f64,
    pub highest: Seen,
    /// Where it comes up, degrees clockwise from true north.
    pub rises_at_deg: f64,
}

impl Flight {
    /// The pass `t` lies in. `None` when it is not up then.
    pub fn at(orbit: &Orbit, watcher: &Watcher, t: f64) -> Option<Self> {
        let up = |t: f64| watcher.look(orbit.at(t)).elevation_deg > 0.0;
        if !up(t) {
            return None;
        }
        // The last moment it is up, going from `t` by `step`.
        let edge = |step: f64| {
            let steps = (LONGEST_S / LOOK_S) as i32;
            let gone = (1..=steps)
                .map(|i| t + f64::from(i) * step)
                .find(|t| !up(*t))?;
            let (mut inside, mut outside) = (gone - step, gone);
            for _ in 0..12 {
                let middle = 0.5 * (inside + outside);
                if up(middle) {
                    inside = middle;
                } else {
                    outside = middle;
                }
            }
            Some(inside)
        };
        let (rise, set) = (edge(-LOOK_S)?, edge(LOOK_S)?);
        let top = (0..=((set - rise) / STEP_S) as i32)
            .map(|i| rise + f64::from(i) * STEP_S)
            .max_by(|a, b| {
                let up = |t: f64| watcher.look(orbit.at(t)).elevation_deg;
                up(*a).total_cmp(&up(*b))
            })?;
        Some(Self {
            rise,
            set,
            top,
            highest: watcher.look(orbit.at(top)),
            rises_at_deg: watcher.look(orbit.at(rise)).bearing_deg,
        })
    }

    /// The first pass to rise after `t`.
    pub fn after(orbit: &Orbit, watcher: &Watcher, t: f64) -> Option<Self> {
        let mut was_up = watcher.look(orbit.at(t)).elevation_deg > 0.0;
        for i in 1..(AHEAD_S / LOOK_S) as i32 {
            let then = t + f64::from(i) * LOOK_S;
            let up = watcher.look(orbit.at(then)).elevation_deg > 0.0;
            if up && !was_up {
                return Self::at(orbit, watcher, then);
            }
            was_up = up;
        }
        None
    }
}

/// A pass said beforehand.
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    pub satellite: u8,
    /// What it was worked out from ends here.
    pub made: f64,
    pub flight: Flight,
    /// Hertz over the channel's own frequency as the radio will read it, from
    /// [`Forecast::from`] on, a point each [`STEP_S`].
    curve: Vec<f64>,
}

impl Forecast {
    /// The satellite's next pass after `made`.
    pub(crate) fn new(satellite: u8, orbit: &Orbit, place: &Place, made: f64) -> Option<Self> {
        let flight = Flight::after(orbit, &Watcher::new(place.at), made)?;
        let here = point(place.at, 0.0);
        let crystal_hz = place.crystal.last()?.ppm * 1e-6 * RING_CHANNEL_HZ;
        let from = flight.rise - MARGIN_S;
        let points = ((flight.set + MARGIN_S - from) / STEP_S).ceil() as i32;
        Some(Self {
            satellite,
            made,
            flight,
            curve: (0..=points)
                .map(|i| from + f64::from(i) * STEP_S)
                .map(|t| slide(orbit.at(t), orbit.velocity(t), here) + crystal_hz)
                .collect(),
        })
    }

    /// The offset said for `t`. `None` where nothing was.
    pub fn offset_hz(&self, t: f64) -> Option<f64> {
        let at = (t - self.flight.rise + MARGIN_S) / STEP_S;
        if at < 0.0 {
            return None;
        }
        let i = at as usize;
        let (a, b) = (self.curve.get(i)?, self.curve.get(i + 1)?);
        Some(a + (b - a) * at.fract())
    }

    /// Its points over the horizon: when, and hertz.
    pub fn points(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        let from = self.flight.rise - MARGIN_S;
        self.curve
            .iter()
            .enumerate()
            .map(move |(i, hz)| (from + i as f64 * STEP_S, *hz))
            .filter(|(t, _)| (self.flight.rise..=self.flight.set).contains(t))
    }
}

/// How a pass differed from what was said of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Late {
    /// Seconds later than said; under zero, earlier.
    pub by_s: f64,
    /// How far off that may be, by the calls' scatter.
    pub within_s: f64,
    /// What the calls read higher than said, all alike: the crystal moved.
    pub off_hz: f64,
}

/// How late the calls of a pass came. `None` until enough of its bend was
/// heard: a crystal that moved and a satellite that is late look the same on
/// a straight piece.
pub fn late(said: &Forecast, calls: &[Call]) -> Option<Late> {
    let heard: Vec<(f64, f64)> = calls
        .iter()
        .filter(|c| (said.flight.rise..=said.flight.set).contains(&c.t))
        .map(|c| (c.t, c.offset_hz))
        .collect();
    if heard.len() < CALLS {
        return None;
    }
    let curve = |t: f64| said.offset_hz(t).unwrap_or(0.0);
    let limit = MARGIN_S - STEP_S;
    let [by_s, off_hz] = robust([0.0, 0.0], [0.05, 1.0], |q, out| {
        out.clear();
        let by = q[0].clamp(-limit, limit);
        out.extend(
            heard
                .iter()
                .map(|(t, hz)| (curve(t - by) + q[1] - hz) / SCALE_HZ),
        );
    })?;
    if by_s.abs() >= limit {
        return None;
    }
    let left = median(
        heard
            .iter()
            .map(|(t, hz)| (curve(t - by_s) + off_hz - hz).abs())
            .collect(),
    )?;
    // What tells lateness from the crystal is how much the slope changes.
    let slopes: Vec<f64> = heard
        .iter()
        .map(|(t, _)| curve(t - by_s + 0.5) - curve(t - by_s - 0.5))
        .collect();
    let mean = slopes.iter().sum::<f64>() / slopes.len() as f64;
    let told: f64 = slopes.iter().map(|s| (s - mean).powi(2)).sum();
    let within_s = 2.0 * 1.48 * left.max(1.0) / told.sqrt();
    (within_s < UNSURE_S).then_some(Late {
        by_s,
        within_s,
        off_hz,
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Fleet, Listener};
    use super::super::{solve, Solution, Span};
    use super::*;

    const HERE: (f64, f64) = (47.497, 19.04);
    const TOLD: f64 = 3.0 * 3600.0;

    /// Six hours of calls, and what the first three say.
    fn night(fleet: &Fleet) -> (Vec<Call>, Solution) {
        let l = Listener {
            fleet,
            place: HERE,
            crystal: |_| 0.4,
            open: |_, up| if up > 5.0 { 0.9 } else { 0.0 },
            seed: 3,
        };
        let calls = l.calls(0.0, 2.0 * TOLD);
        let before = &calls[..calls.partition_point(|c| c.t < TOLD)];
        let s = solve(
            before,
            &[Span {
                from: 0.0,
                to: TOLD,
            }],
        );
        (calls, s)
    }

    /// Forecasts whose pass was heard whole, each with its calls.
    fn passed(calls: &[Call], s: &Solution) -> Vec<(Forecast, Vec<Call>)> {
        s.foretell(TOLD)
            .into_iter()
            .filter(|f| f.flight.set < 2.0 * TOLD)
            .map(|f| {
                let of = calls
                    .iter()
                    .filter(|c| c.satellite == f.satellite && c.t > f.made)
                    .filter(|c| (f.flight.rise..=f.flight.set).contains(&c.t));
                let of = of.copied().collect();
                (f, of)
            })
            .collect()
    }

    #[test]
    fn a_pass_comes_as_it_was_foretold() {
        let (calls, s) = night(&Fleet::new(6));
        let all = passed(&calls, &s);
        let late: Vec<Late> = all.iter().filter_map(|(f, c)| late(f, c)).collect();
        assert!(late.len() > 15, "{} of {}", late.len(), all.len());
        for l in &late {
            assert!(l.by_s.abs() < 3.0 && l.off_hz.abs() < 200.0, "{l:?}");
        }
    }

    /// The same calls two seconds later, and with a crystal that moved.
    #[test]
    fn a_satellite_two_seconds_late_is_said_to_be() {
        let (calls, s) = night(&Fleet::new(6));
        let mut told = 0;
        for (f, calls) in passed(&calls, &s) {
            let Some(as_it_came) = late(&f, &calls) else {
                continue;
            };
            let moved: Vec<Call> = calls
                .iter()
                .map(|c| Call {
                    t: c.t + 2.0,
                    offset_hz: c.offset_hz + 80.0,
                    ..*c
                })
                .collect();
            let Some(l) = late(&f, &moved) else { continue };
            told += 1;
            assert!((l.by_s - as_it_came.by_s - 2.0).abs() < 0.3, "{l:?}");
            assert!((l.off_hz - as_it_came.off_hz - 80.0).abs() < 30.0, "{l:?}");
        }
        assert!(told > 15, "{told}");
    }

    #[test]
    fn a_few_misread_calls_do_not_make_it_late() {
        let (calls, s) = night(&Fleet::new(6));
        let (f, mut calls) = passed(&calls, &s)
            .into_iter()
            .max_by_key(|(_, c)| c.len())
            .unwrap();
        let was = late(&f, &calls).unwrap();
        for c in calls.iter_mut().step_by(20) {
            c.offset_hz = -c.offset_hz + 9000.0;
        }
        let is = late(&f, &calls).unwrap();
        assert!((is.by_s - was.by_s).abs() < 0.5, "{was:?} {is:?}");
    }

    /// While it only comes, a crystal that moved would look like lateness.
    #[test]
    fn the_first_minute_of_a_pass_does_not_say_how_late_it_is() {
        let (calls, s) = night(&Fleet::new(6));
        for (f, calls) in passed(&calls, &s) {
            let first: Vec<Call> = calls
                .iter()
                .filter(|c| c.t < f.flight.rise + 60.0)
                .copied()
                .collect();
            assert_eq!(late(&f, &first), None, "SV {}", f.satellite);
        }
    }

    #[test]
    fn without_an_orbit_or_a_place_nothing_is_foretold() {
        let (calls, s) = night(&Fleet::new(6));
        let known: Vec<u8> = s.foretell(TOLD).iter().map(|f| f.satellite).collect();
        assert!(!known.is_empty());
        assert!(known.iter().all(|n| s.orbits.contains_key(n)));
        let one = calls[0].satellite;
        let few: Vec<Call> = calls
            .iter()
            .filter(|c| c.satellite == one && c.t < 1200.0)
            .copied()
            .collect();
        let s = solve(
            &few,
            &[Span {
                from: 0.0,
                to: 1200.0,
            }],
        );
        assert!(!s.orbits.is_empty() && s.foretell(1200.0).is_empty());
    }

    /// Against the made-up fleet itself, some of them many hours off.
    #[test]
    fn the_next_pass_is_found_beyond_twenty_minutes() {
        let fleet = Fleet::new(6);
        let (_, s) = night(&fleet);
        let watcher = Watcher::new(HERE);
        let told = s.foretell(TOLD);
        assert!(told.iter().any(|f| f.flight.rise - TOLD > 6.0 * 3600.0));
        for f in told {
            let up = |t| {
                let at = fleet.at(usize::from(f.satellite) - 2, t);
                watcher.look(at).elevation_deg
            };
            let Flight { rise, set, top, .. } = f.flight;
            assert!(up(rise - 40.0) < 0.0 && up(rise + 40.0) > 0.0, "{f:?}");
            assert!(up(set - 40.0) > 0.0 && up(set + 40.0) < 0.0);
            assert!((up(top) - f.flight.highest.elevation_deg).abs() < 1.0);
            // None before it.
            let mut t = TOLD + 60.0;
            while up(t) > 0.0 {
                t += 30.0;
            }
            while t < rise - 60.0 {
                assert!(up(t) < 1.5, "SV {} was up at {t}", f.satellite);
                t += 30.0;
            }
        }
    }
}
