// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A made-up fleet heard from a made-up place, from a seed. For tests.

use std::f64::consts::TAU;

use monas_dsp::testkit::Rng;

use super::beams::{seen_from, BEAMS};
use super::{Beacon, Call, Position, Span, RING_CHANNEL_HZ};
use crate::geo::ellipsoid::{cross, dot, length, less, place, point, Km, Watcher};

/// The Earth's turning, radians a second.
const EARTH: f64 = 7.292_115_9e-5;

/// Where the made-up beam lies under its satellite, km ahead and to the
/// right: rings of 3, 9, 15 and 21.
pub fn layout(beam: usize) -> (f64, f64) {
    let (first, of, out) = match beam {
        ..=3 => (1, 3, 300.0),
        4..=12 => (4, 9, 750.0),
        13..=27 => (13, 15, 1150.0),
        _ => (28, 21, 1520.0),
    };
    let turn = TAU * (beam as f64 - first as f64 + 0.5) / of as f64;
    (out * turn.cos(), out * turn.sin())
}

/// The point of the ground that lies so far ahead of a satellite and to its
/// right, about.
fn ground(at: Km, way: Km, (ahead, right): (f64, f64)) -> Km {
    let unit = |v: Km| v.map(|x| x / length(v));
    let up = unit(at);
    let level = dot(way, up);
    let along = unit(less(way, up.map(|v| v * level)));
    let aside = cross(along, up);
    let (a, r) = ((ahead / 6371.0).tan(), (right / 6371.0).tan());
    let p = std::array::from_fn(|i| up[i] + a * along[i] + r * aside[i]);
    unit(p).map(|v| v * 6371.0)
}

/// Sixty-six satellites in six planes, as Iridium flies them, each a little
/// off from the plan.
pub struct Fleet(Vec<[f64; 5]>);

impl Fleet {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let turn = TAU * rng.unit();
        Self(
            (0..66)
                .map(|n| {
                    let (plane, k) = ((n / 11) as f64, (n % 11) as f64);
                    let mut near = |v: f64, by: f64| v + by * (2.0 * rng.unit() - 1.0);
                    [
                        near(86.4f64.to_radians(), 4e-4),
                        near(turn + plane * 31.6f64.to_radians(), 1e-3),
                        near(TAU * (k + 0.5 * (n / 11 % 2) as f64) / 11.0, 1e-3),
                        near(TAU / 6026.0 - 0.35e-6, 0.12e-6),
                        near(-84e-9, 5e-9),
                    ]
                })
                .collect(),
        )
    }

    /// Where number `n` is, km from the Earth's centre and turning with it.
    pub fn at(&self, n: usize, t: f64) -> Km {
        let [tilt, node, phase, rate, turning] = self.0[n];
        // An ellipse with its lowest point furthest north, walked round by
        // Kepler's own equation, and the pull of the Earth's waist on it.
        let (e, waist) = (0.00127, 1.08263e-3 * (6378.137f64 / 7157.3).powi(2));
        let mean = phase + rate * t - TAU / 4.0;
        let bent = (0..6).fold(mean, |b, _| mean + e * b.sin());
        let real = 2.0 * (((1.0 + e) / (1.0f64 - e)).sqrt() * (bent / 2.0).tan()).atan();
        let along = real + TAU / 4.0 + waist / 8.0 * (2.0 * (mean + TAU / 4.0)).sin();
        let out = 7157.3 * (1.0 - e * bent.cos() + waist / 4.0 * (2.0 * along).cos());
        let node = node + (turning - 7.292_115_9e-5) * t;
        let flat = [
            along.cos(),
            along.sin() * tilt.cos(),
            along.sin() * tilt.sin(),
        ];
        [
            flat[0] * node.cos() - flat[1] * node.sin(),
            flat[0] * node.sin() + flat[1] * node.cos(),
            flat[2],
        ]
        .map(|v| v * out)
    }
}

/// What a listener's calls are made up from.
pub struct Listener<'a> {
    pub fleet: &'a Fleet,
    pub place: (f64, f64),
    /// Parts in a million, by time.
    pub crystal: fn(f64) -> f64,
    /// How likely a call from a bearing and an elevation is to be heard.
    pub open: fn(f64, f64) -> f64,
    pub seed: u64,
}

impl Listener<'_> {
    /// The calls heard between `from` and `to`, by time: from each satellite
    /// up, one every four seconds or so, its own place and a beam's in turn.
    pub fn calls(&self, from: f64, to: f64) -> Vec<Call> {
        let mut rng = Rng::new(self.seed);
        let watcher = Watcher::new(self.place);
        let here = point(self.place, 0.0);
        let mut out = Vec::new();
        for n in 0..66usize {
            for i in 0..((to - from) / 4.32) as usize {
                let t = from + (i as f64 + rng.unit()) * 4.32;
                let at = self.fleet.at(n, t);
                let seen = watcher.look(at);
                if seen.elevation_deg <= 0.0
                    || rng.unit() > (self.open)(seen.bearing_deg, seen.elevation_deg)
                {
                    continue;
                }
                let v = less(self.fleet.at(n, t + 0.5), self.fleet.at(n, t - 0.5));
                let d = less(at, here);
                let slide = -dot(d, v) / length(d) / 299_792.458 * RING_CHANNEL_HZ;
                let own = i % 2 == 0;
                let mut beam = 0;
                let km = if own {
                    at
                } else {
                    // The ground under the beam nearest to the listener, 40
                    // km off at most.
                    let way = [v[0] - EARTH * at[1], v[1] + EARTH * at[0], v[2]];
                    let (ahead, right) = seen_from(at, way, here);
                    let far = |b: &usize| {
                        let m = layout(*b);
                        (m.0 - ahead).hypot(m.1 - right)
                    };
                    beam = (1..=BEAMS)
                        .min_by(|a, b| far(a).total_cmp(&far(b)))
                        .unwrap_or(1);
                    let mut by = || 0.25 * (2.0 * rng.unit() - 1.0);
                    let under = place(ground(at, way, layout(beam)));
                    point((under.0 + by(), under.1 + by()), 0.0)
                };
                out.push(Call {
                    t,
                    satellite: n as u8 + 2,
                    beam: beam as u8,
                    km: km.map(|v| (v / 4.0).round() * 4.0),
                    position: if own {
                        Position::Satellite
                    } else {
                        Position::Ground
                    },
                    offset_hz: slide
                        + (self.crystal)(t) * 1e-6 * RING_CHANNEL_HZ
                        + 60.0 * rng.normal_pair().0,
                    level_db: Some(12.0),
                    beacon: Some(Beacon {
                        interval: 48,
                        slot: 1,
                        sub_band: 17,
                    }),
                });
            }
        }
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    }
}

/// The calls of a recording between two of its hours, timed from the first,
/// and when it was running: while it heard anything within ten minutes. A
/// line a call: seconds, milliseconds, satellite, beam, latitude, longitude,
/// height in km, confidence and hertz.
pub fn recorded(path: &str, from: f64, to: f64) -> (Vec<Call>, Vec<Span>) {
    let mut calls = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let v: Vec<f64> = line.split(' ').map(|v| v.parse().unwrap()).collect();
        let t = v[1] / 1e3 - from * 3600.0;
        let own = (700.0..900.0).contains(&v[6]);
        if t < 0.0 || t >= (to - from) * 3600.0 || (v[8] - RING_CHANNEL_HZ).abs() > 60e3 {
            continue;
        }
        // Listed as seen from the Earth's centre, over a ball.
        let (sp, cp) = v[4].to_radians().sin_cos();
        let (sl, cl) = v[5].to_radians().sin_cos();
        let r = 6371.0 + v[6];
        calls.push(Call {
            t,
            satellite: v[2] as u8,
            beam: v[3] as u8,
            km: [r * cp * cl, r * cp * sl, r * sp],
            position: if own {
                Position::Satellite
            } else {
                Position::Ground
            },
            offset_hz: v[8] - RING_CHANNEL_HZ,
            level_db: None,
            beacon: None,
        });
    }
    // The recording does not say when it was running: while it heard anything
    // within five minutes.
    let mut spans: Vec<Span> = Vec::new();
    for c in &calls {
        match spans.last_mut() {
            Some(s) if c.t - s.to <= 600.0 => s.to = c.t,
            _ => spans.push(Span { from: c.t, to: c.t }),
        }
    }
    // It ran on after its last call, too.
    let end = (to - from) * 3600.0;
    if let Some(s) = spans.last_mut().filter(|s| end - s.to <= 600.0) {
        s.to = end;
    }
    (calls, spans)
}
