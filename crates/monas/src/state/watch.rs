// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A band watched whole: which band, how the listener follows it, and what
//! the watch worker last measured and logged.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::signal::listen::bands::Band;
use crate::signal::watch::{FollowMode, Levels, Tracker};
use crate::state::PagerFeed;

/// The margin a channel lights at when the squelch gives none, dB.
pub const LIT_AT_DB: f64 = 12.0;
/// One row of the band's history covers this long, seconds: the strongest
/// each bin read in it, so a short over still shows.
pub const HISTORY_ROW_S: f64 = 0.5;
/// The band's history kept, seconds.
pub const HISTORY_S: f64 = 60.0;

#[derive(Clone, Debug)]
pub struct WatchState {
    /// The band watched; None while nothing is, and the feed is off.
    pub band: Option<&'static Band>,
    pub follow: FollowMode,
    /// Channels never followed, by their index on the band.
    pub skipped: BTreeSet<usize>,
    /// When the watch of this band began.
    pub since: Option<SystemTime>,
    /// The last levels, and when they were taken.
    pub levels: Option<(Instant, Levels)>,
    /// The overs and conversations, as the worker last published them.
    pub tracker: Option<Arc<Tracker>>,
    /// The band's spectrum over the last [`HISTORY_S`], a row each
    /// [`HISTORY_ROW_S`], oldest first; dB under full scale.
    pub history: Option<Arc<VecDeque<Vec<f32>>>>,
    /// The margin a channel opens at, dB, and whether it is
    /// [`LIT_AT_DB`] because the squelch gave none.
    pub open_db: f64,
    pub lit_at_default: bool,
    /// How much longer the channel just heard is held for its reply, s.
    pub hold_left_s: Option<f64>,
    /// The tracker's clock (seconds of the stream) at the last levels, and
    /// the wall clock then, so a time on it can be told as a time of day.
    pub now_s: f64,
    pub now_wall: Option<SystemTime>,
    /// The feed's account.
    pub feed: PagerFeed,
}

impl Default for WatchState {
    fn default() -> Self {
        Self {
            band: None,
            follow: FollowMode::Follow,
            skipped: BTreeSet::new(),
            since: None,
            levels: None,
            tracker: None,
            history: None,
            open_db: LIT_AT_DB,
            lit_at_default: true,
            hold_left_s: None,
            now_s: 0.0,
            now_wall: None,
            feed: PagerFeed::default(),
        }
    }
}

impl WatchState {
    /// A new band, or none: everything measured and logged goes with the old.
    /// The band already watched (the radio brought back over it) keeps its
    /// session, its calls, skips and mode; only what was measured at the old
    /// tuning goes.
    pub fn watch(&mut self, band: Option<&'static Band>) {
        if band.is_some() && band.map(|b| b.id) == self.band.map(|b| b.id) {
            self.levels = None;
            self.history = None;
            self.hold_left_s = None;
            return;
        }
        *self = Self {
            band,
            since: band.map(|_| SystemTime::now()),
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::bands::band;

    /// Watching the band already watched (the radio brought back over it)
    /// keeps the session: its calls, its skips, the mode and when it began.
    /// Only what was measured at the old tuning goes.
    #[test]
    fn watching_the_same_band_again_keeps_the_session() {
        let pmr = band("pmr446");
        let mut w = WatchState::default();
        w.watch(pmr);
        let since = w.since;
        w.skipped.insert(15);
        w.follow = FollowMode::Lock;
        w.tracker = Some(Arc::new(Tracker::new(16)));
        w.history = Some(Arc::new(VecDeque::from([vec![0.0f32; 4]])));
        w.watch(pmr);
        assert_eq!(w.since, since);
        assert!(w.skipped.contains(&15));
        assert_eq!(w.follow, FollowMode::Lock);
        assert!(w.tracker.is_some(), "the calls went");
        assert!(w.levels.is_none() && w.history.is_none());
        // Another band, or none, starts over.
        w.watch(band("lpd433"));
        assert!(w.tracker.is_none() && w.skipped.is_empty());
    }
}
