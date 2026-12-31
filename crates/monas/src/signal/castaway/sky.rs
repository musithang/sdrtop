// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sky as the satellites found it: where they were heard, and where they
//! were and were not.
//!
//! Each ten seconds of listening asks every satellite with a known orbit one
//! thing: it was there, was it heard? The answer goes to the cell of the sky
//! it was in. One call missed says nothing, and a share is not a verdict: from
//! behind a house 20 to 30 % still came in. **A cell nobody flew through is
//! not blocked.** It is not known.

use std::collections::BTreeMap;

use super::orbit::PASS_S;
use super::{Call, Orbit, Span};
use crate::geo::ellipsoid::Watcher;

pub const STEP_S: f64 = 10.0;
/// Degrees a cell is wide and high.
pub const WIDE: f64 = 5.0;
pub const HIGH: f64 = 3.0;
pub const ACROSS: usize = 72;
pub const UP: usize = 30;
/// Steps a cell needs before its share means anything.
pub const ENOUGH: u32 = 3;
/// The rows a direction is read from: 9 to 60 degrees. Lower the ground takes
/// its part, higher a bearing is hardly a direction.
const ROWS: std::ops::Range<usize> = 3..20;
/// Bearings are looked at ten degrees at a time for a direction, two columns.
const BEARINGS: usize = ACROSS / 2;
/// Steps a bearing needs, over all of [`ROWS`].
const FLOWN: u32 = 6;
/// Ways the horizon is told by, north first and round by east.
pub const WAYS: usize = 8;
/// Separate passes that make an edge.
const EDGE: usize = 3;
/// A direction is also read from each piece of the listening this long.
const PIECE_S: f64 = 4.0 * 3600.0;
/// Under this the sky is as good as the same on every side. Of the share
/// heard, added up as arrows: 0 for an open roof, 0.64 for half a sky.
const ONE_SIDED: f64 = 0.12;
/// No direction is said to be better than this: at the one window where it
/// was known it came out 6 and 9 degrees off.
const LEAST_DEG: f64 = 10.0;
/// With one piece only, the most a piece was off there, and a little.
const ONE_PIECE_DEG: f64 = 15.0;
/// With less than a piece. Two hours there were at most 17 degrees from what
/// the whole day said.
const SHORT_DEG: f64 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    /// Steps a satellite was in it while the radio listened.
    pub there: u32,
    /// Of those, the ones it was heard in.
    pub heard: u32,
    /// Separate passes that crossed it.
    pub passes: u32,
}

impl Cell {
    /// The share heard, 0 to 1. `None` where too little flew.
    pub fn share(&self) -> Option<f64> {
        (self.there >= ENOUGH).then_some(self.heard as f64 / self.there as f64)
    }
}

/// Which way it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    /// Not every bearing has been flown through; how many of 36 have. A side
    /// nobody flew past is not a side that is shut.
    Early(usize),
    /// As open on every side.
    AllRound,
    Towards {
        bearing_deg: f64,
        within_deg: f64,
    },
}

/// One step of a satellite over the horizon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f64,
    pub bearing_deg: f32,
    pub elevation_deg: f32,
    pub heard: bool,
}

/// A satellite's way across the sky, a point each [`STEP_S`], without a
/// break: where the radio was not listening it ends and another begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    pub satellite: u8,
    /// Which of the satellite's passes, so two trails can be one.
    pub pass: u32,
    pub points: Vec<Point>,
}

/// One of [`WAYS`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Way {
    /// The share heard, 9 to 60 degrees up. `None` where too little flew.
    pub share: Option<f64>,
    /// From how high up at least half is heard, as three passes have it.
    pub half_from_deg: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    /// Rows from the horizon up, each from north round by east.
    pub cells: Vec<[Cell; ACROSS]>,
    /// By satellite, then by time.
    pub trails: Vec<Trail>,
    /// The direction as each piece of the listening alone has it.
    pieces: Vec<f64>,
    listened_s: f64,
}

/// The sky by the eight ways, [`UP`] rows from the horizon up: coarse enough
/// for several passes to cross each cell in a few hours.
pub type Strips = Vec<[Cell; WAYS]>;

/// Rows two skies must both know of a way before it is compared.
const SHARED: usize = 3;

/// The share heard each way in two skies, over the rows three passes crossed
/// in both and no other: a row only one of them knows would read as a change.
/// Every such row weighs the same, for the passes fall otherwise each time.
pub fn compare(now: &Strips, then: &Strips) -> [Option<(f64, f64)>; WAYS] {
    std::array::from_fn(|w| {
        let share = |c: &Cell| f64::from(c.heard) / f64::from(c.there.max(1));
        let both: Vec<(f64, f64)> = ROWS
            .filter_map(|r| Some((&now.get(r)?[w], &then.get(r)?[w])))
            .filter(|(a, b)| a.passes.min(b.passes) as usize >= EDGE)
            .map(|(a, b)| (share(a), share(b)))
            .collect();
        let n = both.len() as f64;
        (both.len() >= SHARED).then(|| {
            let sum = both.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
            (sum.0 / n, sum.1 / n)
        })
    })
}

type Rows = Vec<[Cell; ACROSS]>;

fn empty() -> Rows {
    vec![[Cell::default(); ACROSS]; UP]
}

impl Sky {
    /// `calls` are those of `orbits`' satellites that fit them, by time.
    pub(super) fn over(
        place: (f64, f64),
        orbits: &BTreeMap<u8, Orbit>,
        calls: &[Call],
        listened: &[Span],
    ) -> Self {
        let watcher = Watcher::new(place);
        let step = |t: f64| (t / STEP_S).round() as i64;
        let mut steps: Vec<i64> = listened
            .iter()
            .flat_map(|s| (s.from / STEP_S).ceil() as i64..=(s.to / STEP_S).floor() as i64)
            .collect();
        steps.sort_unstable();
        steps.dedup();
        let begun = steps.first().copied().unwrap_or(0);
        let piece = |s: i64| ((s - begun) as f64 * STEP_S / PIECE_S) as usize;
        let pieces = steps.last().map_or(0, |s| piece(*s) + 1);
        let mut cells = empty();
        let mut apart = vec![empty(); pieces];
        let mut trails: Vec<Trail> = Vec::new();
        for (n, orbit) in orbits {
            let mut heard: Vec<i64> = calls
                .iter()
                .filter(|c| c.satellite == *n)
                .map(|c| step(c.t))
                .collect();
            heard.sort_unstable();
            // The pass that last crossed each cell, so it counts once.
            let mut last = [[0u32; ACROSS]; UP];
            let (mut pass, mut up) = (0, false);
            let mut before = None;
            for s in &steps {
                let seen = watcher.look(orbit.at(*s as f64 * STEP_S));
                if seen.elevation_deg <= 0.0 {
                    up = false;
                    continue;
                }
                // Out of sight between two stretches of listening, too.
                let away = before.is_none_or(|b| (s - b) as f64 * STEP_S > PASS_S);
                if !up || away {
                    (pass, up) = (pass + 1, true);
                }
                if before.is_none_or(|b| s - b != 1) {
                    trails.push(Trail {
                        satellite: *n,
                        pass,
                        points: Vec::new(),
                    });
                }
                before = Some(*s);
                let row = ((seen.elevation_deg / HIGH) as usize).min(UP - 1);
                let column = (seen.bearing_deg / WIDE) as usize % ACROSS;
                let was = heard.binary_search(s).is_ok() as u32;
                if let Some(trail) = trails.last_mut() {
                    trail.points.push(Point {
                        t: *s as f64 * STEP_S,
                        bearing_deg: seen.bearing_deg as f32,
                        elevation_deg: seen.elevation_deg as f32,
                        heard: was == 1,
                    });
                }
                for grid in [&mut cells, &mut apart[piece(*s)]] {
                    grid[row][column].there += 1;
                    grid[row][column].heard += was;
                }
                if last[row][column] != pass {
                    last[row][column] = pass;
                    cells[row][column].passes += 1;
                }
            }
        }
        let pieces = apart
            .iter()
            .filter_map(|p| arrow(p).ok())
            .filter(|a| a.1 >= ONE_SIDED)
            .map(|a| a.0)
            .collect();
        Self {
            cells,
            trails,
            pieces,
            listened_s: steps.len() as f64 * STEP_S,
        }
    }

    pub fn facing(&self) -> Facing {
        match arrow(&self.cells) {
            Err(known) => Facing::Early(known),
            Ok((bearing_deg, strength)) if strength >= ONE_SIDED => Facing::Towards {
                bearing_deg,
                within_deg: self.scatter(bearing_deg),
            },
            Ok(_) => Facing::AllRound,
        }
    }

    /// The sky by the eight ways.
    pub fn strips(&self) -> Strips {
        let wide = 360.0 / WAYS as f64;
        let mut all = vec![[Cell::default(); WAYS]; UP];
        // The pass that last crossed each, so it counts once: trails come by
        // satellite and pass.
        let mut last = vec![[None; WAYS]; UP];
        for trail in &self.trails {
            let which = (trail.satellite, trail.pass);
            for p in &trail.points {
                let way = ((f64::from(p.bearing_deg) / wide).round() as usize) % WAYS;
                let row = ((f64::from(p.elevation_deg) / HIGH) as usize).min(UP - 1);
                all[row][way].there += 1;
                all[row][way].heard += u32::from(p.heard);
                if last[row][way] != Some(which) {
                    last[row][way] = Some(which);
                    all[row][way].passes += 1;
                }
            }
        }
        all
    }

    /// What is heard each way, and from how high.
    pub fn ways(&self) -> [Way; WAYS] {
        let all = self.strips();
        std::array::from_fn(|w| {
            let (there, heard) = all[ROWS]
                .iter()
                .fold((0, 0), |a, r| (a.0 + r[w].there, a.1 + r[w].heard));
            Way {
                share: (there >= FLOWN).then(|| f64::from(heard) / f64::from(there)),
                // The lowest row is the ground's.
                half_from_deg: (1..UP - 10)
                    .find(|r| {
                        all[*r][w].passes as usize >= EDGE
                            && all[*r][w].heard * 2 >= all[*r][w].there
                    })
                    .map(|r| r as f64 * HIGH),
            }
        })
    }

    /// How far the pieces lie from the whole, as a rule.
    fn scatter(&self, whole: f64) -> f64 {
        if self.listened_s < PIECE_S {
            return SHORT_DEG;
        }
        if self.pieces.len() < 2 {
            return ONE_PIECE_DEG;
        }
        let sum: f64 = self
            .pieces
            .iter()
            .map(|p| ((p - whole + 180.0).rem_euclid(360.0) - 180.0).powi(2))
            .sum();
        (sum / (self.pieces.len() - 1) as f64).sqrt().max(LEAST_DEG)
    }

    /// The direction as each four hours alone have it.
    pub fn pieces(&self) -> &[f64] {
        &self.pieces
    }

    /// The share heard at each ten degrees of bearing, 9 to 60 up.
    pub fn round(&self) -> [Option<f64>; BEARINGS] {
        round(&self.cells)
    }
}

fn round(cells: &Rows) -> [Option<f64>; BEARINGS] {
    std::array::from_fn(|k| {
        let (there, heard) = cells[ROWS]
            .iter()
            .flat_map(|r| &r[2 * k..2 * k + 2])
            .fold((0, 0), |a, c| (a.0 + c.there, a.1 + c.heard));
        (there >= FLOWN).then(|| f64::from(heard) / f64::from(there))
    })
}

/// Every bearing an arrow as long as the share heard there: the way they add
/// up to, and how far, against their lengths laid end to end. A bearing
/// nobody flew past is taken from the two beside it, but not two in a row:
/// then how many are known.
fn arrow(cells: &Rows) -> Result<(f64, f64), usize> {
    let shares = round(cells);
    let known = shares.iter().flatten().count();
    let (mut east, mut north, mut all) = (0.0, 0.0, 0.0);
    for k in 0..BEARINGS {
        let beside = |by: usize| shares[(k + by) % BEARINGS];
        let share = match (beside(0), beside(BEARINGS - 1), beside(1)) {
            (Some(s), ..) => s,
            (None, Some(a), Some(b)) => (a + b) / 2.0,
            _ => return Err(known),
        };
        let (s, c) = ((k as f64 + 0.5) * 2.0 * WIDE).to_radians().sin_cos();
        east += share * s;
        north += share * c;
        all += share;
    }
    let bearing = f64::atan2(east, north).to_degrees().rem_euclid(360.0);
    // Heard from nowhere is no direction either.
    Ok((bearing, east.hypot(north) / f64::max(all, 1e-9)))
}
