// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What Castaway knows: written by `signal::castaway::worker`, read by its
//! screen and the API.
//!
//! The whole state is cloned for every frame of the screen, so the night's
//! calls are not here but with the worker; here are their count, the first
//! of them for the picture drawn before there is a sky, and the last answer
//! worked out, behind an `Arc`.
//!
//! **A place is private.** Nothing here is written to the log.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use crate::signal::castaway::sky::{Facing, Strips, Way, WAYS};
use crate::signal::castaway::time::{Clock, Moved};
use crate::signal::castaway::{Call, Forecast, Solution, Span, Where, PASS_S};

pub use super::pager::PagerFeed as CastawayFeed;

/// Calls kept for the picture before there is a place.
pub const EARLY_MAX: usize = 4000;

/// Whether the samples coming in can be read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Readiness {
    /// No block has come yet.
    #[default]
    Idle,
    Listening,
    /// The ring channel is not in the band the radio is tuned to.
    Beside {
        centre_hz: u64,
        rate_hz: f64,
    },
    /// Too few samples a second.
    TooSlow {
        rate_hz: f64,
    },
}

/// A call, for the picture of pitch against time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Early {
    pub t: f64,
    pub satellite: u8,
    pub offset_hz: f64,
}

/// A satellite that will come up, by the orbit it has flown so far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
    pub satellite: u8,
    pub t: f64,
    pub bearing_deg: f64,
    /// How high it will get.
    pub top_deg: f64,
}

/// How far ahead [`Answer::rises`] looks.
const RISES_S: f64 = 3.0 * 3600.0;

/// What was worked out, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub solution: Solution,
    /// The listening it is from ends here.
    pub t: f64,
    pub took_s: f64,
    /// Those of the next [`RISES_S`], by time.
    pub rises: Vec<Rise>,
    /// The next pass of every satellite with an orbit.
    pub foretold: Vec<Arc<Forecast>>,
    /// Read off the sky once, since a screen asks many times a second.
    pub facing: Option<Facing>,
    pub ways: Option<[Way; WAYS]>,
    pub strips: Option<Strips>,
}

impl Answer {
    pub fn new(solution: Solution, t: f64) -> Self {
        let sky = solution.sky.as_ref();
        let foretold = solution.foretell(t);
        let mut rises: Vec<Rise> = foretold
            .iter()
            .filter(|f| f.flight.rise - t < RISES_S)
            .map(|f| Rise {
                satellite: f.satellite,
                t: f.flight.rise,
                bearing_deg: f.flight.rises_at_deg,
                top_deg: f.flight.highest.elevation_deg,
            })
            .collect();
        rises.sort_by(|a, b| a.t.total_cmp(&b.t));
        Self {
            facing: sky.map(|s| s.facing()),
            ways: sky.map(|s| s.ways()),
            strips: sky.map(|s| s.strips()),
            solution,
            t,
            took_s: 0.0,
            rises,
            foretold: foretold.into_iter().map(Arc::new).collect(),
        }
    }
}

/// A place as it was once worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Said {
    pub t: f64,
    pub at: (f64, f64),
    pub within_km: f64,
}

/// Places kept: from there on every other one is let go.
const SAID_MAX: usize = 256;

/// A sky kept in a file, read back: what was heard each way, and which way
/// that faced. It holds no place.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// The file's name, by which the one before it is found.
    pub file: String,
    /// When it was kept, in words.
    pub when: String,
    pub listened_s: f64,
    /// The bearing and how far off it may be, if it had one.
    pub window: Option<(f64, f64)>,
    pub strips: Strips,
}

/// What the listener has chosen on the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastawayView {
    /// A satellite, by its number: the list's order changes as they fly.
    pub selected: Option<u8>,
    /// The kept sky this one is set against.
    pub against: Option<Arc<Kept>>,
    /// The look of the sky one was following a satellite from, to go back to.
    pub from_panorama: bool,
}

impl CastawayView {
    /// The next of `up` or the one before. From one that has set, the first.
    pub fn step(&mut self, up: &[u8], down: bool) {
        let at = self.selected.and_then(|s| up.iter().position(|n| *n == s));
        let to = match at {
            None => 0,
            Some(i) if down => (i + 1).min(up.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
        };
        if let Some(n) = up.get(to) {
            self.selected = Some(*n);
        }
    }
}

/// How far the satellites' own time has got.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Telling {
    /// Ring calls that named the sub-band their beam tells the time on, and
    /// those of them this tuning reached.
    pub named: u64,
    pub in_reach: u64,
    /// Broadcasts read, and those kept that told the time.
    pub broadcasts: u64,
    pub times: usize,
    /// The ring calls need the computer for themselves.
    pub gave_way: bool,
    /// The radio's rate.
    pub rate_hz: f64,
    /// This computer's clock, seconds since 1970, at [`CastawayState::origin`].
    pub wall_off_s: Option<f64>,
    pub clock: Option<Result<Clock, Moved>>,
}

/// Once the time is known, it is looked for in the last [`LOOK_S`] of every
/// [`ROUND_S`].
const ROUND_S: f64 = 600.0;
const LOOK_S: f64 = 60.0;

impl Telling {
    /// Whether to look for it now.
    pub fn wanted(&self, t: f64) -> bool {
        self.clock.is_none() || t.rem_euclid(ROUND_S) >= ROUND_S - LOOK_S
    }
}

#[derive(Clone, Debug, Default)]
pub struct CastawayState {
    pub view: CastawayView,
    pub feed: CastawayFeed,
    pub readiness: Readiness,
    /// Every time here is in seconds since this moment.
    pub origin: Option<Instant>,
    pub telling: Telling,
    /// Which night it is. Counted on to forget one: the worker sees that and
    /// lets its calls go.
    pub night: u64,
    /// When this night's listening began, and how much of it there was.
    pub begun: Option<f64>,
    pub listened_s: f64,
    pub calls: u64,
    pub early: Arc<Vec<Early>>,
    /// When each satellite was last heard.
    pub last_heard: BTreeMap<u8, f64>,
    /// The calls of each satellite's last pass, by time. A screen's copy of
    /// the state shares them.
    pub passes: BTreeMap<u8, Arc<Vec<Call>>>,
    /// The stretches listened through, by time.
    pub spans: Arc<Vec<Span>>,
    /// By satellite: the pass that was foretold last and has begun, and the
    /// one to come. The first is never worked out again.
    pub foretold: BTreeMap<u8, Vec<Arc<Forecast>>>,
    /// The night before this one was dropped because the computer's clock
    /// jumped.
    pub jumped: bool,
    /// The solver has the calls and has not answered.
    pub solving: bool,
    pub answer: Option<Arc<Answer>>,
    /// The first place worked out and those after it, by time.
    pub said: Arc<Vec<Said>>,
}

impl CastawayState {
    /// Forget all that was heard and worked out, and begin again.
    pub fn forget(&mut self) {
        *self = Self {
            feed: std::mem::take(&mut self.feed),
            readiness: self.readiness,
            origin: self.origin,
            night: self.night + 1,
            // A sky kept is what the next night is for.
            view: CastawayView {
                selected: None,
                against: self.view.against.take(),
                from_panorama: self.view.from_panorama,
            },
            ..Self::default()
        };
    }

    /// Take a call.
    pub fn heard(&mut self, call: Call) {
        self.last_heard.insert(call.satellite, call.t);
        let pass = Arc::make_mut(self.passes.entry(call.satellite).or_default());
        if pass.last().is_some_and(|l| call.t - l.t > PASS_S) {
            pass.clear();
        }
        pass.push(call);
    }

    /// Take what was worked out.
    pub fn answered(&mut self, answer: Answer) {
        self.solving = false;
        // A call found out to be another satellite's is taken back.
        for (n, t) in &answer.solution.misread {
            if let Some(pass) = self.passes.get_mut(n) {
                Arc::make_mut(pass).retain(|c| c.t != *t);
            }
            if self.last_heard.get(n) == Some(t) {
                self.last_heard.remove(n);
            }
        }
        if let Where::Found(p) = &answer.solution.place {
            let said = Arc::make_mut(&mut self.said);
            if said.len() >= SAID_MAX {
                let mut odd = false;
                said.retain(|_| {
                    odd = !odd;
                    odd
                });
            }
            said.push(Said {
                t: answer.t,
                at: p.at,
                within_km: p.within_km,
            });
        }
        for f in &answer.foretold {
            let known = self.foretold.entry(f.satellite).or_default();
            // One that has begun stands as it was said.
            known.retain(|k| k.flight.rise <= answer.t);
            known.drain(..known.len().saturating_sub(1));
            known.push(Arc::clone(f));
        }
        self.answer = Some(Arc::new(answer));
    }

    /// Now, on the calls' clock.
    pub fn time(&self, now: Instant) -> Option<f64> {
        self.origin
            .map(|o| now.saturating_duration_since(o).as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_a_satellite_and_not_a_row() {
        let mut v = CastawayView::default();
        v.step(&[], true);
        assert_eq!(v.selected, None);
        v.step(&[7, 9, 4], true);
        assert_eq!(v.selected, Some(7));
        v.step(&[9, 7, 4], true);
        assert_eq!(v.selected, Some(4));
        v.step(&[9, 7, 4], true);
        assert_eq!(v.selected, Some(4));
        v.step(&[9, 7], false);
        assert_eq!(v.selected, Some(9), "it has set");
    }

    #[test]
    fn forgetting_leaves_nothing_and_says_so_to_the_worker() {
        let mut c = CastawayState {
            origin: Some(Instant::now()),
            readiness: Readiness::Listening,
            night: 3,
            begun: Some(5.0),
            calls: 9,
            solving: true,
            jumped: true,
            ..CastawayState::default()
        };
        c.feed.blocks_in = 7;
        c.last_heard.insert(4, 6.0);
        c.forget();
        assert_eq!((c.night, c.calls, c.begun), (4, 0, None));
        assert!(c.last_heard.is_empty() && c.answer.is_none() && !c.jumped && !c.solving);
        // The radio goes on as it was.
        assert_eq!((c.feed.blocks_in, c.readiness), (7, Readiness::Listening));
        assert!(c.origin.is_some());
    }
}
