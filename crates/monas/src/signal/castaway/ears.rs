// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Listening for the time, beside the ring calls and on a thread of its own.
//!
//! Every ring call names the sub-band its beam's broadcasts are on. The one
//! named most of late that this tuning reaches is listened to ([`pick`]), in
//! two halves, where the last call that named it says the satellite and the
//! crystal put it.
//!
//! **It may cost [`SHARE`] of a core and no more.** A weak broadcast can take
//! a tenth of a second, and there may be many. What is over that is not read;
//! three frames are all it takes.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use monas_iridium::{sub_band_hz, Broadcast, Says};
use num_complex::Complex;

use super::channel::{Down, Half, Piece, SHARED_HZ};
use super::time::{clock, Told};
use super::worker::USABLE;
use super::{Call, Where};
use crate::state::SdrMetrics;

/// How long a call says where to listen.
const NAMED_S: f64 = 120.0;
/// A half of a sub-band: how far its middle is from the whole one's, and how
/// far to each side of it a broadcast is looked for. The outermost of its
/// eight channels are 146 kHz from the middle.
const HALF_HZ: f64 = 77_000.0;
const WIDTH_HZ: f64 = 84_000.0;
/// What of the band one sub-band takes, to each side.
const TAKES_HZ: f64 = HALF_HZ + WIDTH_HZ + 17_500.0;
/// The pitch may leave where it was listened for by this.
const ASTRAY_HZ: f64 = 5_000.0;
/// The share of a core it may cost, and the seconds it may save up.
const SHARE: f64 = 0.15;
const SAVED_S: f64 = 1.0;
/// Frames kept, and for how long.
const KEPT: usize = 400;
const KEPT_S: f64 = 3600.0;
/// A broadcast counts if its satellite's ring calls came in within this.
const UP_S: f64 = 900.0;

/// Where a sub-band's broadcasts come in, `offset_hz` being what a ring call
/// is off by.
fn middle_hz(sub_band: u8, offset_hz: f64) -> Option<f64> {
    sub_band_hz(sub_band).map(|(low, high)| (low + high) / 2.0 + offset_hz)
}

/// Whether a radio tuned to `centre_hz` hears all of a sub-band.
pub(super) fn reaches(centre_hz: u64, rate_hz: f64, sub_band: u8, offset_hz: f64) -> bool {
    middle_hz(sub_band, offset_hz)
        .is_some_and(|m| (m - centre_hz as f64).abs() + TAKES_HZ <= USABLE * rate_hz)
}

/// The sub-band to listen to, the one named most, and what the last call that
/// named it was off by.
pub(super) fn pick(calls: &[Call], centre_hz: u64, rate_hz: f64, now: f64) -> Option<(u8, f64)> {
    let mut named: BTreeMap<u8, (usize, f64)> = BTreeMap::new();
    for c in calls.iter().rev().take_while(|c| c.t > now - NAMED_S) {
        let Some(b) = c.beacon else { continue };
        named.entry(b.sub_band).or_insert((0, c.offset_hz)).0 += 1;
    }
    named
        .into_iter()
        .filter(|(n, (_, off))| reaches(centre_hz, rate_hz, *n, *off))
        .max_by_key(|(_, (calls, _))| *calls)
        .map(|(n, (_, off))| (n, off))
}

/// A block to be searched.
pub(super) struct Slice {
    pub night: u64,
    pub iq: Vec<Complex<f32>>,
    pub first_pair: u64,
    pub centre_hz: u64,
    pub rate_hz: f64,
    /// The night's clock at pair 0.
    pub zero: f64,
    /// As [`pick`] chose them.
    pub band: (u8, f64),
}

/// A sub-band listened to.
struct Ear {
    sub_band: u8,
    offset_hz: f64,
    down: Down,
    halves: [Half<Broadcast>; 2],
    shared: Vec<Complex<f32>>,
}

impl Ear {
    fn new((sub_band, offset_hz): (u8, f64), s: &Slice) -> Option<Self> {
        let half = |middle_hz| {
            Half::new(Piece {
                middle_hz,
                half_width_hz: WIDTH_HZ,
            })
        };
        Some(Self {
            sub_band,
            offset_hz,
            down: Down::new(
                middle_hz(sub_band, offset_hz)?,
                TAKES_HZ,
                SHARED_HZ,
                (s.centre_hz, s.rate_hz, s.first_pair),
            ),
            halves: [half(-HALF_HZ)?, half(HALF_HZ)?],
            shared: Vec::new(),
        })
    }

    /// Whether it still stands where `band` is.
    fn is_on(&self, band: (u8, f64)) -> bool {
        self.sub_band == band.0 && (self.offset_hz - band.1).abs() < ASTRAY_HZ
    }

    /// The broadcasts that ended in `iq`, each with the pair it was at.
    fn push(&mut self, iq: &[Complex<f32>]) -> Vec<(f64, Broadcast)> {
        self.down.push(iq, &mut self.shared);
        let mut heard = Vec::new();
        for half in &mut self.halves {
            half.push(&self.shared, &mut heard);
        }
        let read = heard.into_iter();
        read.map(|(at, h)| (self.down.pair(at), h.call)).collect()
    }
}

pub(super) struct Ears {
    night: u64,
    ear: Option<Ear>,
    /// The tuning, and the pair that comes next.
    at: (u64, f64, u64),
    told: Vec<Told>,
    /// Seconds of a core it may still spend.
    purse: f64,
    share: f64,
}

impl Default for Ears {
    fn default() -> Self {
        Self::with_share(SHARE)
    }
}

impl Ears {
    pub fn with_share(share: f64) -> Self {
        Self {
            night: 0,
            ear: None,
            at: (0, 0.0, 0),
            told: Vec::new(),
            purse: SAVED_S,
            share,
        }
    }

    pub fn work(&mut self, s: Slice, state: &Mutex<SdrMetrics>) {
        if s.night != self.night {
            self.night = s.night;
            self.told.clear();
        }
        if (s.centre_hz, s.rate_hz, s.first_pair) != self.at {
            self.ear = None;
        }
        let pairs = s.iq.len() as u64;
        self.at = (s.centre_hz, s.rate_hz, s.first_pair + pairs);
        self.purse = (self.purse + self.share * pairs as f64 / s.rate_hz).min(SAVED_S);
        // Once spent, it saves up half before it begins again.
        if self.purse < 0.0 || self.ear.is_none() && self.purse < SAVED_S / 2.0 {
            self.ear = None;
            return;
        }
        let begun = Instant::now();
        let heard = self.listen(&s);
        self.purse -= if self.share.is_finite() {
            begun.elapsed().as_secs_f64()
        } else {
            0.0
        };
        if !heard.is_empty() {
            self.tell(s.night, &heard, state);
        }
    }

    /// The broadcasts that ended in this block, by when their word came.
    fn listen(&mut self, s: &Slice) -> Vec<(f64, Broadcast)> {
        if !self.ear.as_ref().is_some_and(|e| e.is_on(s.band)) {
            self.ear = Ear::new(s.band, s);
        }
        let heard = self.ear.as_mut().map_or_else(Vec::new, |e| e.push(&s.iq));
        let read = heard.into_iter();
        read.map(|(pair, b)| (s.zero + pair / s.rate_hz, b))
            .collect()
    }

    fn tell(&mut self, night: u64, heard: &[(f64, Broadcast)], state: &Mutex<SdrMetrics>) {
        let (answer, up) = {
            let m = state.lock().unwrap_or_else(|e| e.into_inner());
            if m.castaway.night != night {
                return;
            }
            let up = heard.iter().map(|(t, b)| {
                let last = m.castaway.last_heard.get(&b.satellite);
                last.is_some_and(|l| t - l < UP_S)
            });
            (m.castaway.answer.clone(), up.collect::<Vec<bool>>())
        };
        let mut read = 0;
        for ((t, b), _) in heard.iter().zip(up).filter(|(_, up)| *up) {
            read += 1;
            if let Says::Time(count) = b.says {
                self.told.push(Told {
                    t: *t,
                    count,
                    later: b.slot,
                    satellite: b.satellite,
                });
            }
        }
        if let Some(newest) = self.told.last().map(|f| f.t) {
            self.told.retain(|f| f.t > newest - KEPT_S);
        }
        let over = self.told.len().saturating_sub(KEPT);
        self.told.drain(..over);
        let none = BTreeMap::new();
        let (orbits, place) = answer.as_ref().map_or((&none, None), |a| {
            let place = match &a.solution.place {
                Where::Found(p) => Some(p.at),
                _ => None,
            };
            (&a.solution.orbits, place)
        });
        let clock = clock(&self.told, orbits, place);
        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        if m.castaway.night != night {
            return;
        }
        let c = &mut m.castaway.telling;
        c.broadcasts += read;
        c.times = self.told.len();
        if clock.is_some() {
            c.clock = clock;
        }
    }
}
