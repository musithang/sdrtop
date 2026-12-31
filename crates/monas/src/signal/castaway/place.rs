// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A place on the ground, from how the calls' pitch slides.
//!
//! A satellite comes at 7.5 km a second and its calls arrive up to 36 kHz
//! high, then as much low once it is past; how steeply it turns over says how
//! far aside it passed. Whatever the radio's own crystal adds is the same for
//! every satellite at that moment, so it falls out by the hour.

use super::fit::{cost, median, solve as linear, weight};
use crate::geo::ellipsoid::{dot, length, less, place, point, Km};

const LIGHT_KM_S: f64 = 299_792.458;
pub(super) const CHANNEL_HZ: f64 = monas_iridium::RING_CHANNEL_HZ;
const HOUR_S: f64 = 3600.0;
/// Hertz a reading is off as a rule.
const SCALE_HZ: f64 = 100.0;
/// Calls it takes.
const CALLS: usize = 40;
/// Readings this far off as a rule are not of one place.
const LOST_HZ: f64 = 400.0;
/// **What more calls do not mend at once.** The satellites pass northwards
/// for half a day and southwards for the other, and a tenth of a second
/// between a call's time and its place moves the listener 0.7 km along with
/// them. Over a day that cancels; at a window whose place is known, whole
/// days came out 0.1 km off and single hours up to 1.3. Two kilometres held
/// every piece of twenty minutes to six hours there. One window only, so no
/// place is said to be better than this.
pub const LEAST_KM: f64 = 2.0;
/// The chance part while there are too few parts to tell it.
const UNTOLD_KM: f64 = 10.0;

/// A call, and where its satellite was.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reading {
    pub t: f64,
    pub at: Km,
    pub velocity: Km,
    pub offset_hz: f64,
}

/// The crystal in one hour of the listening.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hour {
    /// The hour's start, on the calls' clock.
    pub t: f64,
    /// Parts in a million every frequency is read too high by.
    pub ppm: f64,
    pub calls: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Degrees north and east, a map's.
    pub at: (f64, f64),
    /// How far the place may be off, north or east.
    pub within_km: f64,
    /// The part of that that is chance, north and east, from six parts of the
    /// calls against each other. `None` while they are too few.
    pub chance_km: Option<(f64, f64)>,
    /// What is left of a reading once the place is known, as a rule.
    pub residual_hz: f64,
    pub crystal: Vec<Hour>,
    /// Calls the place stands on, and those left out as too far off.
    pub calls: usize,
    pub left_out: usize,
}

/// Offsets north and east of a place, in kilometres.
fn beside(at: (f64, f64), north: f64, east: f64) -> (f64, f64) {
    let across = at.0.to_radians().cos().max(0.01);
    let lon = at.1 + east / (111.32 * across);
    (
        (at.0 + north / 111.2).clamp(-89.9, 89.9),
        (lon + 180.0).rem_euclid(360.0) - 180.0,
    )
}

/// Hertz a call arrives high at `here` because the satellite moves.
pub(super) fn slide(at: Km, velocity: Km, here: Km) -> f64 {
    let d = less(at, here);
    -dot(d, velocity) / length(d) / LIGHT_KM_S * CHANNEL_HZ
}

/// The place that suits `readings` best, going from `at`, with one crystal
/// for each of `groups`; `group` says which a reading is of.
fn settle(
    readings: &[Reading],
    group: impl Fn(&Reading) -> usize,
    groups: usize,
    mut at: (f64, f64),
    crystal: &mut [f64],
    scale: f64,
) -> Option<(f64, f64)> {
    const STEP_KM: f64 = 0.01;
    let total = |at: (f64, f64), crystal: &[f64]| -> f64 {
        let here = point(at, 0.0);
        readings
            .iter()
            .map(|r| {
                cost((slide(r.at, r.velocity, here) + crystal[group(r)] - r.offset_hz) / scale)
            })
            .sum()
    };
    let mut now = total(at, crystal);
    for _ in 0..60 {
        let here = point(at, 0.0);
        let aside = [beside(at, STEP_KM, 0.0), beside(at, 0.0, STEP_KM)].map(|p| point(p, 0.0));
        // Each crystal is met by its own readings only, so it is taken out of
        // the sums and two unknowns are left, however many hours there are.
        let mut own = vec![[0.0f64; 4]; groups];
        let (mut a, mut b) = ([[0.0; 2]; 2], [0.0; 2]);
        for r in readings {
            let model = slide(r.at, r.velocity, here);
            let g = group(r);
            let off = (model + crystal[g] - r.offset_hz) / scale;
            let w = weight(off);
            let s = aside.map(|p| (slide(r.at, r.velocity, p) - model) / STEP_KM / scale);
            own[g][0] += w / scale / scale;
            own[g][1] += w * off / scale;
            for i in 0..2 {
                own[g][2 + i] += w * s[i] / scale;
                b[i] -= w * s[i] * off;
                for j in 0..2 {
                    a[i][j] += w * s[i] * s[j];
                }
            }
        }
        for o in own.iter().filter(|o| o[0] > 0.0) {
            for i in 0..2 {
                b[i] += o[2 + i] * o[1] / o[0];
                for j in 0..2 {
                    a[i][j] -= o[2 + i] * o[2 + j] / o[0];
                }
            }
        }
        let step = linear(a, b)?;
        // Not across half the world on a first guess.
        let far = step[0].hypot(step[1]);
        let mut part = (2000.0 / far.max(1e-9)).min(1.0);
        let better = loop {
            let moved = beside(at, part * step[0], part * step[1]);
            let tuned: Vec<f64> = own
                .iter()
                .zip(crystal.iter())
                .map(|(o, c)| {
                    if o[0] > 0.0 {
                        c - part * (o[1] + o[2] * step[0] + o[3] * step[1]) / o[0]
                    } else {
                        *c
                    }
                })
                .collect();
            let then = total(moved, &tuned);
            if then <= now {
                break Some((moved, tuned, then));
            }
            part *= 0.5;
            if part < 1e-3 {
                break None;
            }
        };
        let Some((moved, tuned, then)) = better else {
            break;
        };
        let settled = now - then <= 1e-10 * now;
        at = moved;
        crystal.copy_from_slice(&tuned);
        now = then;
        if settled {
            break;
        }
    }
    Some(at)
}

/// The place the readings were taken at. `near` is a first guess, to a
/// thousand kilometres or so.
pub(super) fn solve(readings: &[Reading], near: Km) -> Option<Place> {
    let first = readings.iter().map(|r| r.t).reduce(f64::min)?;
    let hour = |r: &Reading| ((r.t - first) / HOUR_S) as usize;
    let hours = readings.iter().map(hour).max()? + 1;
    let mut kept = readings.to_vec();
    let mut crystal = vec![0.0; hours];
    let mut at = place(near);
    let off = |at, crystal: &[f64], r: &Reading| {
        (slide(r.at, r.velocity, point(at, 0.0)) + crystal[hour(r)] - r.offset_hz).abs()
    };
    let usual = |at, crystal: &[f64], kept: &[Reading]| {
        median(kept.iter().map(|r| off(at, crystal, r)).collect()).map(|m| 1.48 * m)
    };
    for scale in [3000.0, 300.0, SCALE_HZ] {
        if kept.len() < CALLS {
            return None;
        }
        at = settle(&kept, hour, hours, at, &mut crystal, scale)?;
        let far = (5.0 * usual(at, &crystal, &kept)?).max(600.0);
        kept.retain(|r| off(at, &crystal, r) < far);
    }
    let residual_hz = usual(at, &crystal, &kept)?;
    if residual_hz > LOST_HZ || kept.len() < CALLS || kept.len() * 2 < readings.len() {
        return None;
    }
    let chance_km = chance(&kept, &crystal, hour, at);
    let (n, e) = chance_km.unwrap_or((UNTOLD_KM, UNTOLD_KM));
    let mut count = vec![0; hours];
    kept.iter().for_each(|r| count[hour(r)] += 1);
    Some(Place {
        at,
        within_km: LEAST_KM.hypot(n.max(e)),
        chance_km,
        residual_hz,
        crystal: (0..hours)
            .filter(|h| count[*h] > 0)
            .map(|h| Hour {
                t: first + h as f64 * HOUR_S,
                ppm: crystal[h] / CHANNEL_HZ * 1e6,
                calls: count[h],
            })
            .collect(),
        calls: kept.len(),
        left_out: readings.len() - kept.len(),
    })
}

/// How far chance alone moves the place: six parts of the listening solved
/// each for itself, their spread over the root of their number.
fn chance(
    kept: &[Reading],
    crystal: &[f64],
    hour: impl Fn(&Reading) -> usize,
    at: (f64, f64),
) -> Option<(f64, f64)> {
    const PARTS: usize = 6;
    let part = kept.len().div_ceil(PARTS);
    if part < CALLS {
        return None;
    }
    let mut in_order: Vec<Reading> = kept
        .iter()
        .map(|r| Reading {
            offset_hz: r.offset_hz - crystal[hour(r)],
            ..*r
        })
        .collect();
    in_order.sort_by(|a, b| a.t.total_cmp(&b.t));
    let across = 111.32 * at.0.to_radians().cos();
    let places: Vec<(f64, f64)> = in_order
        .chunks(part)
        .filter_map(|p| settle(p, |_| 0, 1, at, &mut [0.0], SCALE_HZ))
        .map(|p| {
            let east = (p.1 - at.1 + 180.0).rem_euclid(360.0) - 180.0;
            ((p.0 - at.0) * 111.2, east * across)
        })
        .collect();
    let n = places.len() as f64;
    if places.len() < PARTS - 1 {
        return None;
    }
    let spread = |v: &dyn Fn(&(f64, f64)) -> f64| {
        let mean = places.iter().map(v).sum::<f64>() / n;
        let sum: f64 = places.iter().map(|p| (v(p) - mean).powi(2)).sum();
        (sum / (n - 1.0) / n).sqrt()
    };
    Some((spread(&|p| p.0), spread(&|p| p.1)))
}
