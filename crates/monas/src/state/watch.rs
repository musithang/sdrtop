// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A band watched whole: which band, how the listener follows it, and what
//! the watch worker last measured and logged.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::signal::listen::bands::Band;
use crate::signal::watch::{FollowMode, Levels, Signal, Tracker};
use crate::sked::airports::Desk;
use crate::state::listen::ListenTuning;
use crate::state::PagerFeed;

/// The margin a channel lights at when the squelch gives none, dB.
pub const LIT_AT_DB: f64 = 12.0;
/// The band's history kept, seconds.
pub const HISTORY_S: f64 = 60.0;
/// A broadcast carrier counts as heard this far over the band's floor, dB.
pub const CARRIER_HEARD_DB: f64 = 10.0;
/// The listened carrier's level kept, seconds.
pub const MINUTE_S: f64 = 60.0;
/// The listened channel's level kept on an amateur band, seconds.
pub const TWO_MINUTES_S: f64 = 120.0;
/// How long each second of a band that never stops is kept, seconds.
pub const HOUR_S: f64 = 3600.0;
/// How long a band scan watches each band, seconds.
pub const SCAN_HOLD_S: f64 = 6.0;

/// A band scan: the amateur bands it visits, the one it is on and since
/// when, and the band and tuning it began from (no band when none was
/// watched), to return to.
#[derive(Clone, Debug, PartialEq)]
pub struct Scan {
    pub bands: Vec<&'static str>,
    pub at: usize,
    pub since: Instant,
    pub from: (Option<&'static str>, Option<ListenTuning>),
}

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
    keep_last(minute, at_s, snr_db, MINUTE_S);
}

/// Keep `value` at `at_s` seconds of the stream, and the last `span_s`
/// before it; a time before the last kept is a stream begun again, and what
/// came before goes.
pub fn keep_last(kept: &mut VecDeque<(f64, f64)>, at_s: f64, value: f64, span_s: f64) {
    if kept.back().is_some_and(|&(t, _)| at_s < t) {
        kept.clear();
    }
    kept.push_back((at_s, value));
    while kept.front().is_some_and(|&(t, _)| at_s - t > span_s) {
        kept.pop_front();
    }
}

/// A beacon frequency as it was heard: each beacon's last turn on it, and
/// how far the host's clock is from the air's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BeaconHeard {
    pub freq_hz: u64,
    /// By the beacon's place in the rotation: when its last turn began
    /// (Unix seconds, by the host's clock) and which of its four dashes were
    /// heard in it.
    pub slots: BTreeMap<usize, (i64, [bool; 4])>,
    /// The median of when the keying began in the last turns heard, seconds
    /// after the host's clock said the turn began; None until one is heard.
    pub clock_off_s: Option<f64>,
}

/// The band's spectrum as it was measured, a row each level, oldest first;
/// dB under full scale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BandHistory {
    /// How much of the stream one row covers, seconds.
    pub row_s: f64,
    pub rows: Arc<VecDeque<Vec<f32>>>,
}

/// One second of a band whose stations never stop: what each channel held
/// and the band's spectrum, both averaged over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Second {
    /// When it ended, seconds of the stream.
    pub at_s: f64,
    /// Each channel's level over the band's floor, dB; None where the radio
    /// did not hold it.
    pub snr_db: Vec<Option<f64>>,
    /// From the band's low edge to its high, dB under full scale. Another
    /// rate gives another number of bins across the same band.
    pub spectrum_dbfs: Vec<f32>,
}

/// The seconds kept, oldest first. A break in the stream is a hole in their
/// times.
pub type Seconds = Arc<VecDeque<Arc<Second>>>;

#[derive(Clone, Debug)]
pub struct WatchState {
    /// The band watched; None while nothing is, and the feed is off.
    pub band: Option<&'static Band>,
    /// An airport's desk watched on the band in place of its channels:
    /// the desk's frequencies are the channels, by their index on it.
    pub desk: Option<Arc<Desk>>,
    /// The listener's own frequency added to the desk, Hz: the last of
    /// its frequencies, kept while the same airport is watched.
    pub own_hz: Option<u64>,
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
    /// The last [`HOUR_S`], second by second, on a band that never stops;
    /// empty on any other.
    pub hour: Seconds,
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
    /// The signals found in an amateur band's voice segment, lowest first.
    pub signals: Arc<Vec<Signal>>,
    /// The floor under each bin of the history's rows, dB under full scale;
    /// empty but on an amateur band.
    pub floor: Arc<Vec<f32>>,
    /// The listened channel's level over the last [`TWO_MINUTES_S`] on an
    /// amateur band: seconds of the stream, dB over the floor.
    pub listened_two: VecDeque<(f64, f64)>,
    /// The band's beacon frequency, when the radio holds it.
    pub beacon: Option<BeaconHeard>,
    /// The part of an amateur band's voice segment inside the radio's
    /// usable span, Hz; None until measured, and on any other band.
    pub window: Option<(f64, f64)>,
    /// Where the history's rows lie on an amateur band: the first bin's
    /// frequency and the width of a bin, Hz; None until measured, and on
    /// any other band.
    pub grid: Option<(f64, f64)>,
    /// The band scan, while one runs.
    pub scan: Option<Scan>,
    /// The feed's account.
    pub feed: PagerFeed,
}

impl Default for WatchState {
    fn default() -> Self {
        Self {
            band: None,
            desk: None,
            own_hz: None,
            follow: FollowMode::Follow,
            skipped: BTreeSet::new(),
            since: None,
            levels: None,
            tracker: None,
            history: None,
            hour: Arc::default(),
            open_db: LIT_AT_DB,
            lit_at_default: true,
            hold_left_s: None,
            now_s: 0.0,
            now_wall: None,
            visits: BTreeMap::new(),
            listened_minute: VecDeque::new(),
            land: false,
            carriers: Vec::new(),
            signals: Arc::default(),
            floor: Arc::default(),
            listened_two: VecDeque::new(),
            beacon: None,
            window: None,
            grid: None,
            scan: None,
            feed: PagerFeed::default(),
        }
    }
}

impl WatchState {
    /// A new band, or none: everything measured and logged goes with the old,
    /// but the bands' visits and a band scan, which outlive any one band.
    /// The band already watched (the radio brought back over it) keeps its
    /// session, its calls, skips and mode; only what was measured at the old
    /// tuning goes.
    pub fn watch(&mut self, band: Option<&'static Band>) {
        if band.is_some() && band.map(|b| b.id) == self.band.map(|b| b.id) {
            self.levels = None;
            self.history = None;
            self.carriers.clear();
            self.hold_left_s = None;
            self.signals = Arc::default();
            self.floor = Arc::default();
            self.listened_two.clear();
            self.beacon = None;
            self.window = None;
            self.grid = None;
            return;
        }
        *self = Self {
            band,
            since: band.map(|_| SystemTime::now()),
            visits: std::mem::take(&mut self.visits),
            scan: self.scan.take(),
            ..Self::default()
        };
    }
}

impl WatchState {
    /// An airport's desk on the airband, or the airband whole with none.
    /// The same desk again keeps its session, as [`WatchState::watch`] keeps
    /// a band's; another, or the band whole, starts afresh.
    pub fn watch_desk(&mut self, desk: Option<Arc<Desk>>) {
        let air = crate::signal::listen::bands::band("aviation");
        let same = self.band.map(|b| b.id) == air.map(|b| b.id)
            && self.desk.as_ref().map(|d| d.ident) == desk.as_ref().map(|d| d.ident);
        if same {
            self.watch(air);
            self.desk = desk;
            return;
        }
        self.watch(None);
        self.watch(air);
        self.desk = desk;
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

    fn desk(ident: &'static str) -> Arc<Desk> {
        Arc::new(Desk {
            ident,
            freqs: Vec::new(),
        })
    }

    #[test]
    fn the_same_desk_again_keeps_the_session_and_another_starts_afresh() {
        let mut w = WatchState::default();
        w.watch_desk(Some(desk("LOWW")));
        assert_eq!(w.band.map(|b| b.id), Some("aviation"));
        assert_eq!(w.desk.as_ref().map(|d| d.ident), Some("LOWW"));
        let since = w.since;
        assert!(since.is_some());
        w.skipped.insert(2);
        w.tracker = Some(Arc::new(Tracker::new(3)));
        w.watch_desk(Some(desk("LOWW")));
        assert_eq!(w.since, since);
        assert!(w.skipped.contains(&2) && w.tracker.is_some());
        std::thread::sleep(std::time::Duration::from_millis(2));
        w.watch_desk(Some(desk("LOAV")));
        assert_eq!(w.desk.as_ref().map(|d| d.ident), Some("LOAV"));
        assert!(w.tracker.is_none() && w.skipped.is_empty());
        assert_ne!(w.since, since);
    }

    #[test]
    fn no_desk_watches_the_airband_whole_and_a_band_drops_the_desk() {
        let mut w = WatchState::default();
        w.watch_desk(Some(desk("LOWW")));
        w.watch_desk(None);
        assert_eq!(w.band.map(|b| b.id), Some("aviation"));
        assert!(w.desk.is_none() && w.tracker.is_none());
        w.watch_desk(Some(desk("LOWW")));
        w.watch(band("pmr446"));
        assert!(w.desk.is_none());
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
