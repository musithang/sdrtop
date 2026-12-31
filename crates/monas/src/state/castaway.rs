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

use crate::signal::castaway::sky::{Facing, Way, WAYS};
use crate::signal::castaway::{Solution, Where};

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

/// What was worked out, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub solution: Solution,
    /// The listening it is from ends here.
    pub t: f64,
    pub took_s: f64,
    /// By time.
    pub rises: Vec<Rise>,
    /// Read off the sky once, since a screen asks many times a second.
    pub facing: Option<Facing>,
    pub ways: Option<[Way; WAYS]>,
}

impl Answer {
    pub fn new(solution: Solution, t: f64, took_s: f64, rises: Vec<Rise>) -> Self {
        let sky = solution.sky.as_ref();
        Self {
            facing: sky.map(|s| s.facing()),
            ways: sky.map(|s| s.ways()),
            solution,
            t,
            took_s,
            rises,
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

#[derive(Clone, Debug, Default)]
pub struct CastawayState {
    pub feed: CastawayFeed,
    pub readiness: Readiness,
    /// Every time here is in seconds since this moment.
    pub origin: Option<Instant>,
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
            ..Self::default()
        };
    }

    /// Take what was worked out.
    pub fn answered(&mut self, answer: Answer) {
        self.solving = false;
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
