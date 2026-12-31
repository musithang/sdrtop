// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A made-up fleet heard from a made-up place, from a seed. For tests.

use std::f64::consts::TAU;

use monas_dsp::testkit::Rng;

use super::{Call, Position, Span, RING_CHANNEL_HZ};
use crate::geo::ellipsoid::{dot, length, less, place, point, Km, Watcher};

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
                let km = if own {
                    at
                } else {
                    // A beam's middle lies between the listener and the
                    // ground under the satellite, or a little beyond.
                    let (la, lo) = self.place;
                    let by = |r: &mut Rng| 3.0 * (2.0 * r.unit() - 1.0);
                    let near = point((la + by(&mut rng), lo + by(&mut rng)), 0.0);
                    debug_assert!(place(near).0.is_finite());
                    near
                };
                out.push(Call {
                    t,
                    satellite: n as u8 + 2,
                    beam: (i % 48) as u8,
                    km: km.map(|v| (v / 4.0).round() * 4.0),
                    position: if own {
                        Position::Satellite
                    } else {
                        Position::Ground
                    },
                    offset_hz: slide
                        + (self.crystal)(t) * 1e-6 * RING_CHANNEL_HZ
                        + 60.0 * rng.normal_pair().0,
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
    (calls, spans)
}
