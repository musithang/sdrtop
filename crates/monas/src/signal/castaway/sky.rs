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
    /// Less than half of the sky has been flown through; the share that has.
    Early(f64),
    /// As open on every side.
    AllRound,
    Towards {
        bearing_deg: f64,
        within_deg: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    /// Rows from the horizon up, each from north round by east.
    pub cells: Vec<[Cell; ACROSS]>,
    /// The direction as each piece of the listening alone has it.
    pieces: Vec<f64>,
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
            for s in &steps {
                let seen = watcher.look(orbit.at(*s as f64 * STEP_S));
                if seen.elevation_deg <= 0.0 {
                    up = false;
                    continue;
                }
                if !up {
                    (pass, up) = (pass + 1, true);
                }
                let row = ((seen.elevation_deg / HIGH) as usize).min(UP - 1);
                let column = (seen.bearing_deg / WIDE) as usize % ACROSS;
                let was = heard.binary_search(s).is_ok() as u32;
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
            .filter(|p| crossed(p) > 0.2)
            .filter_map(arrow)
            .filter(|a| a.1 >= ONE_SIDED)
            .map(|a| a.0)
            .collect();
        Self { cells, pieces }
    }

    /// The share of the sky's cells that enough has flown through.
    pub fn crossed(&self) -> f64 {
        crossed(&self.cells)
    }

    pub fn facing(&self) -> Facing {
        let crossed = self.crossed();
        if crossed < 0.5 {
            return Facing::Early(crossed);
        }
        match arrow(&self.cells) {
            Some((bearing_deg, strength)) if strength >= ONE_SIDED => Facing::Towards {
                bearing_deg,
                within_deg: self.scatter(bearing_deg),
            },
            _ => Facing::AllRound,
        }
    }

    /// How far the pieces lie from the whole, as a rule.
    fn scatter(&self, whole: f64) -> f64 {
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

    /// The share heard at each bearing, 9 to 60 degrees up.
    pub fn round(&self) -> [Option<f64>; ACROSS] {
        round(&self.cells)
    }
}

fn crossed(cells: &Rows) -> f64 {
    let rows = &cells[ROWS];
    let enough = rows.iter().flatten().filter(|c| c.there >= ENOUGH).count();
    enough as f64 / (rows.len() * ACROSS) as f64
}

fn round(cells: &Rows) -> [Option<f64>; ACROSS] {
    std::array::from_fn(|k| {
        let sum = cells[ROWS].iter().fold(Cell::default(), |a, r| Cell {
            there: a.there + r[k].there,
            heard: a.heard + r[k].heard,
            passes: 0,
        });
        sum.share()
    })
}

/// Every bearing an arrow as long as the share heard there: the way they add
/// up to, and how far, against their lengths laid end to end.
fn arrow(cells: &Rows) -> Option<(f64, f64)> {
    let (mut east, mut north, mut all) = (0.0, 0.0, 0.0);
    for (k, share) in round(cells).iter().enumerate() {
        let share = share.unwrap_or(0.0);
        let (s, c) = ((k as f64 + 0.5) * WIDE).to_radians().sin_cos();
        east += share * s;
        north += share * c;
        all += share;
    }
    (all > 0.0).then(|| {
        (
            f64::atan2(east, north).to_degrees().rem_euclid(360.0),
            east.hypot(north) / all,
        )
    })
}
