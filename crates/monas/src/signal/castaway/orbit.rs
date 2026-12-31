// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A satellite's orbit, from what it says of its own place.
//!
//! A call gives the place in steps of 4 km, now and then, while the satellite
//! is overhead. An orbit through those says where it was at every other
//! moment, too: also when it was up there and nothing was heard, which is the
//! whole of what a sky map needs.
//!
//! **It is not a circle.** The whole fleet flies 9 km lower in the north than
//! over the equator and 9 km higher in the south: the one ellipse the Earth's
//! uneven pull leaves standing still, so nobody has to steer against it. The
//! satellites say so themselves in the heights they give. Taken for circles,
//! they put a listener 3 to 4 km from where he was.
//!
//! The orbit's plane itself turns, slowly, because the Earth is not a ball.
//! Five numbers to find, the ellipse being everyone's. One pass hardly tells the slow three (the
//! tilt, the rate, the plane's turning), so they start from what the whole
//! fleet is built to, and leave it as far as the calls say.

use std::f64::consts::TAU;

use super::fit::{median, robust};
use crate::geo::ellipsoid::{cross, length, less, Km};

/// The Earth's turning, radians a second.
const EARTH: f64 = 7.292_115_9e-5;
/// From the Earth's centre, the middle of the ellipse.
const RADIUS_KM: f64 = 7157.3;
/// How far from a circle it is, lowest at its northernmost. Both this and the
/// radius are what 66 satellites said of their own heights over two days
/// (0.00126 and 0.00129), not what puts a listener in the right place.
const ELLIPSE: f64 = 0.001_27;
/// The Earth's waist pulls each of them down and up twice a turn: its J2
/// times the square of its radius over the orbit's.
const WAIST: f64 = 1.082_63e-3 * (6378.137 / RADIUS_KM) * (6378.137 / RADIUS_KM);
/// Once round, radians a second.
const RATE: f64 = TAU / 6026.0;
/// How the fleet flies, and how far from it one of them may be: tilt in
/// radians, rate over [`RATE`] and the plane's turning in radians a second.
/// The spread is several times what 66 satellites showed over two days.
const TILT: (f64, f64) = (1.507_96, 1e-3);
const FASTER: (f64, f64) = (-0.35e-6, 1e-6);
const TURNING: (f64, f64) = (-84e-9, 20e-9);
/// Kilometres a call's place is off as a rule: its step, and its age.
const SCALE_KM: f64 = 8.0;
/// How far a call may be from its satellite's orbit. Its place is some
/// seconds old at most.
pub(super) const ASTRAY_KM: f64 = 60.0;
/// More than this between calls and it is another pass.
pub(crate) const PASS_S: f64 = 300.0;
/// Calls and seconds of one pass that make an orbit.
const CALLS: usize = 8;
const SPAN_S: f64 = 30.0;

/// Times count from wherever the calls' do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    tilt: f64,
    node: f64,
    phase: f64,
    faster: f64,
    turning: f64,
    /// What `node` and `phase` are the values at.
    from: f64,
    /// How far the calls' places lie from it, the middle one, km.
    pub off_km: f64,
}

/// How far round from the node, and how far out, a satellite is that would be
/// `even` round if it went at one speed. To the ellipse's second power.
fn uneven(even: f64) -> (f64, f64) {
    let round = even - 2.0 * ELLIPSE * even.cos()
        + (WAIST / 8.0 - 1.25 * ELLIPSE * ELLIPSE) * (2.0 * even).sin();
    let out = 1.0 - ELLIPSE * round.sin() + WAIST / 4.0 * (2.0 * round).cos();
    (round, out * RADIUS_KM)
}

/// `p` turned about the Earth's axis.
fn turned(p: Km, angle: f64) -> Km {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

/// Slices of `t` with no gap longer than a pass allows.
pub(super) fn passes(t: &[f64]) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        if from >= t.len() {
            return None;
        }
        let to = (from + 1..t.len())
            .find(|i| t[*i] - t[*i - 1] > PASS_S)
            .unwrap_or(t.len());
        let out = from..to;
        from = to;
        Some(out)
    })
}

impl Orbit {
    fn new(q: [f64; 5], from: f64) -> Self {
        let [tilt, node, phase, faster, turning] = q;
        Self {
            tilt,
            node,
            phase,
            faster,
            turning,
            from,
            off_km: 0.0,
        }
    }

    /// The orbit through places a satellite gave, by time. `None` while there
    /// is no pass with enough of them.
    pub fn fit(said: &[(f64, Km)]) -> Option<Self> {
        let t: Vec<f64> = said.iter().map(|s| s.0).collect();
        let first = passes(&t).max_by_key(|p| p.len())?;
        if first.len() < CALLS || t[first.end - 1] - t[first.start] < SPAN_S {
            return None;
        }
        // As directions, with the Earth's turning taken off.
        let from = t[first.start + first.len() / 2];
        let fixed: Vec<Km> = said
            .iter()
            .map(|(t, p)| {
                let r = length(*p);
                turned(p.map(|v| v / r), EARTH * (t - from))
            })
            .collect();
        let few = (first.len() / 3).min(7);
        let middle = |r: std::ops::Range<usize>| -> Option<Km> {
            let mut out = [0.0; 3];
            for (i, o) in out.iter_mut().enumerate() {
                *o = median(fixed[r.clone()].iter().map(|p| p[i]).collect())?;
            }
            Some(out)
        };
        let a = middle(first.start..first.start + few)?;
        let b = middle(first.end - few..first.end)?;
        let axis = cross(a, b);
        let node = axis[0].atan2(-axis[1]);
        let along = a[0] * node.cos() + a[1] * node.sin();
        let begun = t[first.start + few / 2] - from;
        let phase = (a[2] / TILT.0.sin()).atan2(along) - RATE * begun;
        let mut q = [TILT.0, node, phase, FASTER.0, TURNING.0];
        // From the one pass outwards, so the count of turns is never in
        // doubt; and once more without the places that are not on it at all,
        // which are calls read wrong and still pull a little.
        let reaches = [900.0, 7200.0, 21_600.0, 86_400.0, f64::INFINITY];
        for (reach, astray) in reaches
            .map(|r| (r, f64::INFINITY))
            .into_iter()
            .chain([(f64::INFINITY, ASTRAY_KM)])
        {
            let so_far = Orbit::new(q, from);
            let off = |i: usize| length(less(so_far.fixed(t[i]), fixed[i])) * RADIUS_KM;
            let near: Vec<usize> = (0..t.len())
                .filter(|i| (t[*i] - from).abs() < reach && off(*i) < astray)
                .collect();
            q = robust(q, [1e-5, 1e-5, 1e-5, 1e-9, 1e-9], |q, out| {
                out.clear();
                let o = Orbit::new(*q, from);
                for i in &near {
                    let d = less(o.fixed(t[*i]), fixed[*i]);
                    out.extend(d.map(|v| v * RADIUS_KM / SCALE_KM));
                }
                out.push((q[0] - TILT.0) / TILT.1);
                out.push((q[3] - FASTER.0) / FASTER.1);
                out.push((q[4] - TURNING.0) / TURNING.1);
            })?;
        }
        let mut orbit = Orbit::new(q, from);
        orbit.off_km = median(
            t.iter()
                .zip(&fixed)
                .map(|(t, p)| length(less(orbit.fixed(*t), *p)) * RADIUS_KM)
                .collect(),
        )?;
        (orbit.off_km < 25.0).then_some(orbit)
    }

    fn round(&self, t: f64) -> (f64, f64) {
        uneven(self.phase + (RATE + self.faster) * (t - self.from))
    }

    /// The direction at `t`, not turning with the Earth.
    fn fixed(&self, t: f64) -> Km {
        let dt = t - self.from;
        let (sw, cw) = self.round(t).0.sin_cos();
        let (so, co) = (self.node + self.turning * dt).sin_cos();
        let (si, ci) = self.tilt.sin_cos();
        [cw * co - sw * ci * so, cw * so + sw * ci * co, sw * si]
    }

    /// Where it is at `t`, as the ground sees it.
    pub fn at(&self, t: f64) -> Km {
        turned(self.fixed(t), -EARTH * (t - self.from)).map(|v| v * self.round(t).1)
    }

    /// Kilometres a second, as the ground sees it.
    pub fn velocity(&self, t: f64) -> Km {
        less(self.at(t + 0.5), self.at(t - 0.5))
    }

    /// The same among the stars, along the axes that turn with the Earth.
    pub fn way(&self, t: f64) -> Km {
        let (at, v) = (self.at(t), self.velocity(t));
        [v[0] - EARTH * at[1], v[1] + EARTH * at[0], v[2]]
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Fleet;
    use super::*;

    fn said(f: &Fleet, n: usize, passes: impl Fn(f64) -> bool) -> Vec<(f64, Km)> {
        (0..8640)
            .map(|i| i as f64 * 10.0)
            .filter(|t| passes(*t))
            .map(|t| (t, f.at(n, t).map(|v| (v / 4.0).round() * 4.0)))
            .collect()
    }

    fn worst(o: &Orbit, f: &Fleet, n: usize, t: impl Iterator<Item = f64>) -> f64 {
        t.map(|t| length(less(o.at(t), f.at(n, t))))
            .fold(0.0, f64::max)
    }

    #[test]
    fn an_orbit_comes_back_from_passes_over_a_day() {
        let f = Fleet::new(1);
        // Ten minutes of each turn, ten turns of the fourteen.
        let calls = said(&f, 5, |t| t % 6026.0 < 600.0 && t < 60_260.0);
        let o = Orbit::fit(&calls).unwrap();
        let off = worst(&o, &f, 5, (0..864).map(|i| i as f64 * 100.0));
        assert!(off < 3.0 && o.off_km < 4.0, "{off} km");
    }

    #[test]
    fn one_pass_tells_where_the_next_will_be() {
        let f = Fleet::new(2);
        for n in [0, 17, 40, 65] {
            let o = Orbit::fit(&said(&f, n, |t| (1000.0..1500.0).contains(&t))).unwrap();
            let off = worst(&o, &f, n, (0..60).map(|i| 7000.0 + i as f64 * 10.0));
            assert!(off < 60.0, "{off} km");
        }
    }

    /// What the heights show: low in the north, high in the south.
    #[test]
    fn the_orbit_is_lower_in_the_north_than_in_the_south() {
        let f = Fleet::new(4);
        let o = Orbit::fit(&said(&f, 3, |t| t < 600.0)).unwrap();
        let far = |north: bool| {
            let at = (0..603).map(|i| o.at(i as f64 * 10.0));
            let pole = at.max_by(|a, b| {
                let up = |p: &Km| if north { p[2] } else { -p[2] };
                up(a).total_cmp(&up(b))
            });
            length(pole.unwrap())
        };
        let lower = far(false) - far(true);
        assert!((17.0..19.5).contains(&lower), "{lower} km");
    }

    #[test]
    fn a_few_calls_make_no_orbit() {
        let f = Fleet::new(3);
        assert_eq!(Orbit::fit(&[]), None);
        assert_eq!(Orbit::fit(&said(&f, 1, |t| t < 60.0)), None);
        // One a turn, however many: no pass has two.
        assert_eq!(Orbit::fit(&said(&f, 1, |t| t % 6030.0 < 5.0)), None);
    }
}
