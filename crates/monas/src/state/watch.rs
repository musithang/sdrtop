// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A band watched whole: which band, how the listener follows it, and what
//! the watch worker last measured and logged.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::signal::listen::bands::Band;
use crate::signal::watch::{FollowMode, Levels, Tracker};
use crate::state::PagerFeed;

/// The margin a channel lights at when the squelch gives none, dB.
pub const LIT_AT_DB: f64 = 12.0;
/// The band's history kept, seconds.
pub const HISTORY_S: f64 = 60.0;
/// A broadcast carrier counts as heard this far over the band's floor, dB.
pub const CARRIER_HEARD_DB: f64 = 10.0;
/// The listened carrier's level kept, seconds.
pub const MINUTE_S: f64 = 60.0;

/// What one raster frequency of a shortwave band is, by the last level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carrier {
    /// A carrier stands on it: over the floor and over its neighbours.
    Heard,
    /// Measured, and nothing stands on it.
    Quiet,
    /// On the radio's own DC, where the radio's offset is no station.
    OnDc,
    /// Outside the radio's window.
    Outside,
}

/// A shortwave band as it was when last watched: how many carriers were
/// heard on it, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visit {
    pub heard: usize,
    pub at: SystemTime,
}

/// Keep the listened carrier's level `snr_db` at `at_s` seconds of the
/// stream, and the last [`MINUTE_S`] before it; a time before the last kept
/// is a stream begun again, and what came before goes.
pub fn keep_minute(minute: &mut VecDeque<(f64, f64)>, at_s: f64, snr_db: f64) {
    if minute.back().is_some_and(|&(t, _)| at_s < t) {
        minute.clear();
    }
    minute.push_back((at_s, snr_db));
    while minute.front().is_some_and(|&(t, _)| at_s - t > MINUTE_S) {
        minute.pop_front();
    }
}

/// The band's spectrum as it was measured, a row each level, oldest first;
/// dB under full scale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BandHistory {
    /// How much of the stream one row covers, seconds.
    pub row_s: f64,
    pub rows: Arc<VecDeque<Vec<f32>>>,
}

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
    /// The band's spectrum over the last [`HISTORY_S`].
    pub history: Option<BandHistory>,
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
    /// The shortwave bands visited, by id, kept while the program runs.
    pub visits: BTreeMap<&'static str, Visit>,
    /// The listened carrier's level over the last [`MINUTE_S`]: seconds of
    /// the stream, dB over the band's floor.
    pub listened_minute: VecDeque<(f64, f64)>,
    /// The listener is put on the band's best station once its first
    /// levels are in.
    pub land: bool,
    /// Each raster frequency of a shortwave band, by the last level; empty
    /// until one is in, and on any other band.
    pub carriers: Vec<Carrier>,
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
            visits: BTreeMap::new(),
            listened_minute: VecDeque::new(),
            land: false,
            carriers: Vec::new(),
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
            self.carriers.clear();
            self.hold_left_s = None;
            return;
        }
        *self = Self {
            band,
            since: band.map(|_| SystemTime::now()),
            visits: std::mem::take(&mut self.visits),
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
        w.history = Some(BandHistory {
            row_s: 0.1,
            rows: Arc::new(VecDeque::from([vec![0.0f32; 4]])),
        });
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

    #[test]
    fn a_visit_is_kept_when_the_band_changes() {
        let mut w = WatchState::default();
        w.watch(band("sw_41"));
        let at = SystemTime::now();
        w.visits.insert("sw_41", Visit { heard: 15, at });
        w.listened_minute.push_back((1.0, 20.0));
        w.land = true;
        w.watch(band("sw_49"));
        assert_eq!(w.visits.get("sw_41"), Some(&Visit { heard: 15, at }));
        assert!(w.listened_minute.is_empty() && !w.land);
        w.watch(None);
        assert_eq!(w.visits.len(), 1, "a visit outlives the watch");
    }

    #[test]
    fn the_listened_minute_holds_sixty_seconds() {
        let mut minute = VecDeque::new();
        for k in 0..700 {
            keep_minute(&mut minute, k as f64 * 0.1, 20.0);
        }
        let (first, last) = (minute.front().unwrap().0, minute.back().unwrap().0);
        assert!((last - first - MINUTE_S).abs() < 0.11, "{first} to {last}");
        // The stream started again: what came before is another minute.
        keep_minute(&mut minute, 0.5, 18.0);
        assert_eq!(minute.len(), 1);
    }
}
