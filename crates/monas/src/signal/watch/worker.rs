// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The worker that watches a band on the radio's stream: its levels, its
//! log, and the listener moved to whoever talks.
//!
//! **Its own feed, never the listener's.** The band's stages run on a
//! queue of their own, so a slow watch costs the watch a block, never the
//! sound a gap. **Times are the samples' own**: the clock is the pairs the
//! stream has given over its rate, lost pairs included, so an over's length
//! is what was transmitted, not when this thread got round to it.
//!
//! Per level: everything is worked out with no lock held, then one lock
//! block writes it and, when the follower says so, moves the listener.
//!
//! **A shortwave band is carriers.** Its stations are measured carrier by
//! carrier, a carrier counts as heard over its neighbours and
//! [`CARRIER_HEARD_DB`] over the floor, the one on the radio's own DC never
//! (a band wider than the radio keeps clear of DC is watched with DC on its
//! middle, and the radio's offset there is no station). Each level updates
//! the band's visit and the listened carrier's last minute, and once, when
//! the watch began, puts the listener on the band's best station.
//!
//! **A band that never stops is stations to compare.** Nothing on it is an
//! over, so there is no log and nobody to follow. Its levels are averaged
//! second by second and kept for an hour; a second the stream broke in is
//! left out, a hole in the times. The listener is put on the strongest
//! channel once a station is heard, and each channel is listened to for
//! alerts (see the `alerts` module beside this one).
//!
//! **An amateur band is voices.** It is watched over its voice segment for
//! the station's Region (every Region's with no position) and its beacon
//! frequency, at a bin fine enough to see a voice's edge. Each level is a
//! row for the voice finder, the listened channel's level over two minutes,
//! and on the beacon frequency the turn each beacon is sending by the
//! host's clock; the listener is put on the strongest voice once one is
//! found, when the watch began off the segment.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use crossbeam_channel::Receiver;
use num_complex::Complex;

use super::alerts::AlertWatch;
use super::LaneCutter;
use super::{
    dashes, heard, keying_start, next_channel, watch_centre_hz, BandSpec, BandWatch, FollowMode,
    Measure, Sideband, Signal, SignalKind, Tracker, VoiceFinder, BELOW_HZ, CARRIER_HZ,
    LANE_AUDIO_HZ, REPLY_HOLD_S, USABLE_SPAN,
};
use crate::geo::bandplan::{self, Mark, Segment};
use crate::geo::itu::{self, Region};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::listen::bands::{pieces, Band};
use crate::signal::listen::ListenMode;
use crate::signal::listen::SquelchKind;
use crate::signal::stream::plan_block;
use crate::sked::airports::{self, Desk};
use crate::sked::ncdxf;
use crate::sked::Broadcast;
use crate::state::alerts::AlertStore;
use crate::state::overs::OverStore;
use crate::state::watch::{
    keep_last, keep_minute, BandHistory, BeaconHeard, Carrier, Second, Seconds, Visit,
    CARRIER_HEARD_DB, HISTORY_S, HOUR_S, LIT_AT_DB, TWO_MINUTES_S,
};
use crate::state::SdrMetrics;

/// The watch feed's consumer. See the module comment.
pub struct WatchWorker {
    rx: Receiver<StreamBlock>,
    state: Arc<Mutex<SdrMetrics>>,
    geometry: SampleGeometry,
}

impl WatchWorker {
    pub fn new(
        rx: Receiver<StreamBlock>,
        state: Arc<Mutex<SdrMetrics>>,
        geometry: SampleGeometry,
    ) -> Self {
        Self {
            rx,
            state,
            geometry,
        }
    }

    /// Until the feed's sender is gone.
    pub fn run(self) {
        let mut session = Session::new(self.geometry);
        while let Ok(block) = self.rx.recv() {
            session.block(&block, &self.state);
        }
    }
}

/// The band's place in a stream: its spec, the radio's centre and rate,
/// and how many channels it has (a desk gains one with the listener's own
/// frequency).
type Built = (&'static str, u64, u64, usize);

/// What the worker carries from one block to the next.
struct Session {
    geometry: SampleGeometry,
    iq: Vec<Complex<f32>>,
    band: Option<(Built, BandWatch)>,
    /// The watch the log is for (its band, and when it began), and the log.
    log: Option<(Watched, Tracker)>,
    last_seq: u64,
    drop_ref: Option<u64>,
    next_pair: Option<u64>,
    /// Seconds of stream since the watch began.
    clock_s: f64,
    /// A break since the last level, to be marked on it.
    broken: bool,
    /// The band's history, a row each level.
    history: BandHistory,
    /// The listened carrier's last minute, and the frequency it is of.
    minute: std::collections::VecDeque<(f64, f64)>,
    minute_of: Option<u64>,
    /// A desk's lanes and what is kept of them; None for a band.
    lanes: Option<Lanes>,
    /// The channels of a band that never stops, listened to for alerts.
    alerts: Option<AlertWatch>,
    /// The last break in the stream, seconds of it: an over the log carries
    /// across it is kept again from there.
    break_s: f64,
    /// The middle of the band as the band watch was built for it, Hz.
    spec_mid_hz: f64,
    /// An amateur band's voices, listened channel and beacon.
    ssb: Option<SsbWatch>,
    /// The levels summed so far for the history's next row, and how many,
    /// on a band whose rows each average several.
    averaging: Option<(Vec<f64>, usize)>,
    /// A band that never stops, second by second, and the second being
    /// summed.
    hour: Seconds,
    second: Option<SecondSum>,
}

/// A second of a band that never stops as it adds up, in linear power.
struct SecondSum {
    /// When it began, seconds of the stream.
    from_s: f64,
    levels: usize,
    /// Each channel's power over the floor's.
    over: Vec<Option<f64>>,
    spectrum: Vec<f64>,
}

/// The most the band's history holds, bytes.
const HISTORY_BYTES: f64 = 32e6;

/// The sound kept before and after an over, seconds.
const MARGIN_S: f64 = 0.3;
/// How much of each lane is held for the margin before an over, seconds:
/// enough for the margin and the levels it takes the log to open one.
const BEFORE_HELD_S: f64 = 2.0;

/// Each channel of a desk cut to its own sound, the last of it held, and
/// the over each is keeping.
struct Lanes {
    cutter: LaneCutter,
    out: Vec<Vec<f32>>,
    before: Vec<std::collections::VecDeque<f32>>,
    keeping: Vec<Option<Keeping>>,
}

/// An over being kept: its id in the store, when the log began it, and,
/// once it ended, how many samples of the margin after it are still to come.
struct Keeping {
    id: u64,
    over_start_s: f64,
    after_left: Option<usize>,
}

impl Lanes {
    fn new(watch: &BandWatch, width_hz: f64) -> Self {
        let n = watch.offsets().len();
        Self {
            cutter: LaneCutter::new(watch.offsets(), watch.rate_hz(), width_hz),
            out: vec![Vec::new(); n],
            before: vec![std::collections::VecDeque::new(); n],
            keeping: (0..n).map(|_| None).collect(),
        }
    }

    /// The band's latest block: each lane's sound held, and given to the
    /// over it keeps.
    fn push(&mut self, band_iq: &[Complex<f32>], overs: &OverStore) {
        self.cutter.push(band_iq, &mut self.out);
        let held = (BEFORE_HELD_S * LANE_AUDIO_HZ) as usize;
        for ((sound, before), keeping) in
            self.out.iter().zip(&mut self.before).zip(&mut self.keeping)
        {
            before.extend(sound.iter().copied());
            let extra = before.len().saturating_sub(held);
            before.drain(..extra);
            let Some(k) = keeping else {
                continue;
            };
            match &mut k.after_left {
                None => overs.append(k.id, sound),
                Some(left) => {
                    let n = (*left).min(sound.len());
                    overs.append(k.id, &sound[..n]);
                    *left -= n;
                    if *left == 0 {
                        *keeping = None;
                    }
                }
            }
        }
    }

    /// The log's latest level: an over it opened is begun, with the margin
    /// before it, and one it closed is ended, the margin after it to come.
    fn level(
        &mut self,
        tracker: &Tracker,
        desk: &'static str,
        hz_of: &[Option<u64>],
        at_s: f64,
        break_s: f64,
        overs: &OverStore,
    ) {
        let open = tracker.open();
        for ch in 0..self.keeping.len() {
            let live = open.iter().find(|o| o.0 == ch).map(|o| o.1);
            let kept = self.keeping[ch]
                .as_ref()
                .map(|k| (k.over_start_s, k.after_left.is_none()));
            match (live, kept) {
                (Some(start), Some((was, _))) if start == was => {}
                (Some(start), _) => {
                    let from = start.max(break_s);
                    let n = (((at_s - from) + MARGIN_S) * LANE_AUDIO_HZ) as usize;
                    let before = &self.before[ch];
                    let skip = before.len().saturating_sub(n);
                    let sound: Vec<f32> = before.iter().skip(skip).copied().collect();
                    let id = overs.begin(
                        desk,
                        ch,
                        hz_of[ch].unwrap_or(0),
                        unix_s() - (at_s - from),
                        &sound,
                    );
                    self.keeping[ch] = Some(Keeping {
                        id,
                        over_start_s: start,
                        after_left: None,
                    });
                }
                (None, Some((_, true))) => {
                    if let Some(k) = &mut self.keeping[ch] {
                        let o = last_over(tracker, ch);
                        overs.end(
                            k.id,
                            unix_s() - o.and_then(|o| o.end_s).map_or(0.0, |e| at_s - e),
                            o.map_or(0.0, |o| o.peak_db),
                            o.is_some_and(|o| o.heard),
                            o.is_some_and(|o| o.gap),
                        );
                        k.after_left = Some((MARGIN_S * LANE_AUDIO_HZ) as usize);
                    }
                }
                _ => {}
            }
        }
    }

    /// A break, or the radio moved: every over being kept ends there,
    /// marked, and the lanes start afresh.
    fn break_off(&mut self, tracker: Option<&Tracker>, overs: &OverStore) {
        for (ch, keeping) in self.keeping.iter_mut().enumerate() {
            if let Some(k) = keeping.take() {
                if k.after_left.is_none() {
                    let o = tracker.and_then(|t| last_over(t, ch));
                    overs.end(
                        k.id,
                        unix_s(),
                        o.map_or(0.0, |o| o.peak_db),
                        o.is_some_and(|o| o.heard),
                        true,
                    );
                }
            }
        }
        self.before.iter_mut().for_each(|b| b.clear());
        self.cutter.reset();
    }
}

/// Now, seconds since the Unix epoch: what an over is dated by.
fn unix_s() -> f64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// The log's last over on a channel.
fn last_over(tracker: &Tracker, ch: usize) -> Option<&super::Over> {
    tracker
        .calls()
        .iter()
        .rev()
        .find(|c| c.channel == ch)?
        .overs
        .last()
}

/// What a level is decided against, read in one lock block.
/// One watch: its band, when it began, and how many channels it has. The
/// same band watched again after a pause is another watch, with a log of
/// its own, and so is a desk with a frequency added or taken off.
type Watched = (&'static str, Option<std::time::SystemTime>, usize);

struct Asked {
    band: &'static Band,
    desk: Option<Arc<Desk>>,
    since: Option<std::time::SystemTime>,
    follow: FollowMode,
    skipped: BTreeSet<usize>,
    open_db: f64,
    lit_at_default: bool,
    listened_hz: Option<u64>,
    listened_mode: Option<ListenMode>,
    tone_hz: Option<f32>,
    land: bool,
    position: Option<(f64, f64)>,
    overs: Arc<OverStore>,
    alerts: Arc<AlertStore>,
}

impl Session {
    fn new(geometry: SampleGeometry) -> Self {
        Self {
            geometry,
            iq: Vec::new(),
            band: None,
            log: None,
            last_seq: 0,
            drop_ref: None,
            next_pair: None,
            clock_s: 0.0,
            broken: false,
            history: BandHistory::default(),
            minute: std::collections::VecDeque::new(),
            minute_of: None,
            lanes: None,
            alerts: None,
            break_s: 0.0,
            spec_mid_hz: 0.0,
            ssb: None,
            averaging: None,
            hour: Seconds::default(),
            second: None,
        }
    }

    /// The desk's lanes go: every over being kept ends here, marked.
    fn end_lanes(&mut self, overs: &OverStore) {
        if let Some(mut lanes) = self.lanes.take() {
            lanes.break_off(self.log.as_ref().map(|(_, t)| t), overs);
            self.break_s = self.clock_s;
        }
    }

    /// The alerts' channels go, and so does every message being kept.
    fn end_alerts(&mut self, store: &AlertStore) {
        if let Some(a) = self.alerts.take() {
            a.left(store);
        }
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>) {
        let asked = {
            let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(band) = m.watch.band else {
                let (overs, alerts) = (m.overs.clone(), m.alerts.clone());
                drop(m);
                self.end_lanes(&overs);
                self.end_alerts(&alerts);
                self.band = None;
                self.log = None;
                return;
            };
            let (open_db, lit_at_default) = match m.listen.squelch {
                SquelchKind::Snr { open_db } => (open_db, false),
                SquelchKind::Off | SquelchKind::Tone { .. } => (LIT_AT_DB, true),
            };
            m.watch.feed.blocks_in += 1;
            m.watch.feed.last_block = Some(Instant::now());
            Asked {
                band,
                desk: m.watch.desk.clone(),
                since: m.watch.since,
                follow: m.watch.follow,
                skipped: m.watch.skipped.clone(),
                open_db,
                lit_at_default,
                listened_hz: m.listen.tuning.map(|t| t.hz),
                listened_mode: m.listen.tuning.map(|t| t.mode),
                tone_hz: m.listen.heard.as_ref().and_then(|h| h.tone_hz),
                land: m.watch.land,
                position: m.home.position(),
                overs: m.overs.clone(),
                alerts: m.alerts.clone(),
            }
        };
        let plan = plan_block(b.seq, b.gap_before, self.last_seq, self.drop_ref);
        let started = self.drop_ref.is_some();
        self.last_seq = b.seq;
        self.drop_ref = Some(b.seq);
        crate::signal::demod::decode(&b.bytes, self.geometry, usize::MAX, &mut self.iq);
        let pairs = self.iq.len() as u64;
        let lost = match self.next_pair {
            Some(next) if next != b.first_pair => b.first_pair.saturating_sub(next),
            _ => 0,
        };
        self.next_pair = Some(b.first_pair + pairs);
        if !(b.rate_hz.is_finite() && b.rate_hz > 0.0) {
            return;
        }

        // A desk's frequencies are its channels; None is a frequency that
        // is no channel, never watched.
        // An amateur band has no channels: its voices are found where they
        // are.
        let ssb = is_ssb(asked.band);
        let hz_of: Vec<Option<u64>> = match &asked.desk {
            Some(d) => d.freqs.iter().map(|f| f.hz).collect(),
            None if ssb => Vec::new(),
            None => asked.band.channels().iter().map(|c| Some(c.hz)).collect(),
        };
        let watched = (asked.band.id, asked.since, hz_of.len());
        if self.log.as_ref().map(|(w, _)| *w) != Some(watched) {
            self.end_lanes(&asked.overs);
            self.end_alerts(&asked.alerts);
            self.log = Some((watched, Tracker::new(hz_of.len())));
            self.band = None;
            self.clock_s = 0.0;
            self.history = BandHistory::default();
            self.ssb = None;
            self.hour = Seconds::default();
            self.second = None;
        }
        let key = (asked.band.id, b.centre_hz, b.rate_hz.to_bits(), hz_of.len());
        if self.band.as_ref().map(|(k, _)| *k) != Some(key) {
            let spec = match &asked.desk {
                Some(d) => spec_of_desk(d, b.centre_hz as f64, b.rate_hz),
                None if ssb => {
                    spec_of_ssb(asked.band, asked.position, b.centre_hz as f64, b.rate_hz)
                }
                None => spec_of(asked.band),
            };
            let Some(spec) = spec else {
                return;
            };
            self.spec_mid_hz = (spec.lo_hz + spec.hi_hz) / 2.0;
            self.ssb = None;
            self.end_lanes(&asked.overs);
            let width_hz = spec.channel_width_hz;
            let watch = BandWatch::new(spec, b.centre_hz as f64, b.rate_hz);
            self.lanes = asked.desk.as_ref().map(|_| Lanes::new(&watch, width_hz));
            if let Some(alerts) = &mut self.alerts {
                alerts.moved(&watch, width_hz, &asked.alerts);
            } else if asked.band.never_stops() {
                let hz: Vec<u64> = asked.band.channels().iter().map(|c| c.hz).collect();
                self.alerts = Some(AlertWatch::new(&watch, &hz, width_hz));
            }
            self.band = Some((key, watch));
            self.second = None;
            self.broken = self.broken || started;
        } else if started && (!plan.contiguous || lost > 0) {
            if let Some((_, w)) = &mut self.band {
                w.reset();
            }
            if let Some(lanes) = &mut self.lanes {
                lanes.break_off(self.log.as_ref().map(|(_, t)| t), &asked.overs);
                self.break_s = self.clock_s;
            }
            if let Some(alerts) = &mut self.alerts {
                alerts.broken(lost as f64 / b.rate_hz, &asked.alerts);
            }
            self.broken = true;
            let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
            m.watch.feed.gaps += 1;
            m.watch.feed.blocks_lost += plan.dropped;
            m.watch.feed.last_loss = Some(Instant::now());
        }
        self.clock_s += lost as f64 / b.rate_hz;
        let at_s = self.clock_s + pairs as f64 / b.rate_hz;
        self.clock_s = at_s;

        let Some((_, watch)) = &mut self.band else {
            return;
        };
        let levels = watch.push(&self.iq);
        if let Some(lanes) = &mut self.lanes {
            if let Some(l) = &levels {
                let noise = 10f64.powf(l.floor_dbfs / 10.0);
                lanes.cutter.set_noise_power(Some(noise));
            }
            lanes.push(watch.band_iq(), &asked.overs);
        }
        if let Some(alerts) = &mut self.alerts {
            alerts.push(watch.band_iq(), unix_s(), &asked.alerts);
        }
        let Some(levels) = levels else {
            return;
        };
        let row_s = watch.level_every_s();
        let bin_hz = watch.bin_hz();
        let Some((_, tracker)) = &mut self.log else {
            return;
        };
        let gap = std::mem::take(&mut self.broken);
        let never_stops = asked.band.never_stops();
        if !never_stops {
            tracker.push(&levels, at_s, gap, asked.open_db);
        }
        if let (Some(lanes), Some(desk)) = (&mut self.lanes, &asked.desk) {
            lanes.level(
                tracker,
                desk.ident,
                &hz_of,
                at_s,
                self.break_s,
                &asked.overs,
            );
        }
        let channels = asked.band.channels();
        let listened = asked.listened_hz.and_then(|hz| {
            hz_of
                .iter()
                .position(|c| c.is_some_and(|c| c.abs_diff(hz) <= 2))
        });
        tracker.note_listened(listened, asked.tone_hz);
        // A desk's broadcasts are never followed, and its roles rank
        // channels that open at once.
        let (never, weights) = match &asked.desk {
            Some(d) => {
                let mut never = asked.skipped.clone();
                never.extend(
                    d.freqs
                        .iter()
                        .enumerate()
                        .filter(|(_, f)| f.broadcast)
                        .map(|(i, _)| i),
                );
                let weights = d.freqs.iter().map(|f| airports::weight(&f.kind)).collect();
                (never, weights)
            }
            None => (asked.skipped.clone(), Vec::new()),
        };
        let next = (!never_stops)
            .then(|| next_channel(tracker, listened, asked.follow, &never, &weights, at_s))
            .flatten();
        let open_now = listened.is_some_and(|l| tracker.open().iter().any(|o| o.0 == l));
        let hold_left_s = listened
            .filter(|_| !open_now)
            .and_then(|l| tracker.last_end_s(l))
            .map(|end| REPLY_HOLD_S - (at_s - end))
            .filter(|left| *left > 0.0);
        let shortwave = (!pieces(asked.band).is_empty())
            .then(|| self.carriers(&asked, &levels, b.centre_hz, bin_hz, listened, at_s));
        let voices = if ssb {
            self.voices(&asked, &levels, b.centre_hz as f64, b.rate_hz, bin_hz, at_s)
        } else {
            None
        };
        let published = Arc::new(
            self.log
                .as_ref()
                .map_or_else(|| Tracker::new(hz_of.len()), |(_, t)| t.clone()),
        );
        self.keep(&levels.spectrum_dbfs, row_s);
        let history = self.history.clone();
        let strongest = if never_stops && self.keep_second(&levels, at_s, row_s, gap) {
            self.hour.back().and_then(|s| strongest(&s.snr_db))
        } else {
            None
        };
        let hour = Seconds::clone(&self.hour);

        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        // The watch may have gone, or begun again, while the level was
        // worked out.
        if m.watch.band.map(|b| b.id) != Some(asked.band.id) || m.watch.since != asked.since {
            return;
        }
        m.watch.levels = Some((Instant::now(), levels));
        m.watch.tracker = Some(published);
        m.watch.history = Some(history);
        m.watch.hour = hour;
        if let Some(ch) = strongest.filter(|_| asked.land && m.watch.land) {
            m.watch.land = false;
            if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                let _ = crate::engine::command::retune_within_span(&mut m, channels[ch].hz);
            }
        }
        m.watch.open_db = asked.open_db;
        m.watch.lit_at_default = asked.lit_at_default;
        m.watch.hold_left_s = hold_left_s;
        m.watch.now_s = at_s;
        m.watch.now_wall = Some(SystemTime::now());
        if let Some(sw) = shortwave {
            m.watch.visits.insert(asked.band.id, sw.visit);
            m.watch.listened_minute = sw.minute;
            m.watch.carriers = sw.each;
            if asked.land && m.watch.land {
                m.watch.land = false;
                if let Some(ch) = sw.land {
                    if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                        let _ = crate::engine::command::retune_within_span(&mut m, channels[ch].hz);
                    }
                }
            }
        }
        if let Some(v) = voices {
            m.watch.visits.insert(asked.band.id, v.visit);
            m.watch.signals = Arc::new(v.signals);
            m.watch.floor = Arc::new(v.floor);
            m.watch.listened_two = v.listened_two;
            m.watch.beacon = v.beacon;
            m.watch.window = Some(v.window);
            m.watch.grid = Some(v.grid);
            if asked.land && m.watch.land && (v.land.is_some() || v.land_given_up) {
                m.watch.land = false;
                if let Some(hz) = v.land {
                    if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                        let _ = crate::engine::command::retune_within_span(&mut m, hz);
                    }
                }
            }
        }
        if let Some(hz) = next.and_then(|ch| hz_of[ch]) {
            // Only while the listener is where this was decided for.
            if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                let _ = crate::engine::command::retune_within_span(&mut m, hz);
            }
        }
    }
}

/// What a shortwave band's level comes to, worked out with no lock held.
struct Carriers {
    each: Vec<Carrier>,
    visit: Visit,
    minute: std::collections::VecDeque<(f64, f64)>,
    /// Where the listener lands, when the watch is to land it.
    land: Option<usize>,
}

impl Session {
    /// The carriers heard on a shortwave band's level, its visit, the
    /// listened carrier's minute and where to land.
    fn carriers(
        &mut self,
        asked: &Asked,
        levels: &super::Levels,
        centre_hz: u64,
        bin_hz: f64,
        listened: Option<usize>,
        at_s: f64,
    ) -> Carriers {
        let channels = asked.band.channels();
        let on_dc =
            |i: usize| (channels[i].hz as f64 - centre_hz as f64).abs() <= CARRIER_HZ + bin_hz;
        let each: Vec<Carrier> = (0..channels.len())
            .map(|i| match levels.channels.get(i).copied().flatten() {
                None => Carrier::Outside,
                Some(_) if on_dc(i) => Carrier::OnDc,
                Some(_) if heard(levels, i, CARRIER_HEARD_DB) => Carrier::Heard,
                Some(_) => Carrier::Quiet,
            })
            .collect();
        let lit: Vec<bool> = each.iter().map(|c| *c == Carrier::Heard).collect();
        let snr: Vec<Option<f64>> = levels
            .channels
            .iter()
            .map(|c| c.map(|c| c.snr_db))
            .collect();
        let listened_hz = listened.map(|l| channels[l].hz);
        if listened_hz != self.minute_of {
            self.minute.clear();
            self.minute_of = listened_hz;
        }
        if let Some(s) = listened.and_then(|l| snr[l]) {
            keep_minute(&mut self.minute, at_s, s);
        }
        let land = asked.land.then(|| {
            let (lo, hi) = asked.band.edges().unwrap_or((0.0, 0.0));
            let on_air = crate::sked::schedule().on_air(
                (lo / 1e3) as f32,
                (hi / 1e3) as f32,
                SystemTime::now(),
            );
            landing(&snr, &lit, &on_air, asked.position, channels)
        });
        Carriers {
            each,
            visit: Visit {
                heard: lit.iter().filter(|&&h| h).count(),
                at: SystemTime::now(),
            },
            minute: self.minute.clone(),
            land: land.flatten(),
        }
    }

    /// Add a level, `row_s` of the stream long and ending at `at_s`, to the
    /// second it is in; true when that completes the second and it is kept.
    /// After a `gap` the second begins again: half of one is not a second.
    fn keep_second(&mut self, levels: &super::Levels, at_s: f64, row_s: f64, gap: bool) -> bool {
        if gap {
            self.second = None;
        }
        let sum = self.second.get_or_insert_with(|| SecondSum {
            from_s: at_s - row_s,
            levels: 0,
            over: vec![None; levels.channels.len()],
            spectrum: vec![0.0; levels.spectrum_dbfs.len()],
        });
        sum.levels += 1;
        for (s, c) in sum.over.iter_mut().zip(&levels.channels) {
            if let Some(c) = c {
                *s.get_or_insert(0.0) += 10f64.powf(c.snr_db / 10.0);
            }
        }
        for (s, &v) in sum.spectrum.iter_mut().zip(&levels.spectrum_dbfs) {
            *s += 10f64.powf(f64::from(v) / 10.0);
        }
        if at_s - sum.from_s < 1.0 - row_s / 2.0 {
            return false;
        }
        let Some(sum) = self.second.take() else {
            return false;
        };
        let n = sum.levels as f64;
        let db = |p: f64| 10.0 * (p / n).max(1e-20).log10();
        let kept = Second {
            at_s,
            snr_db: sum.over.iter().map(|o| o.map(db)).collect(),
            spectrum_dbfs: sum.spectrum.iter().map(|&p| db(p) as f32).collect(),
        };
        // A copy only while the state still holds the last one, and then of
        // the pointers alone.
        let hour = Arc::make_mut(&mut self.hour);
        hour.push_back(Arc::new(kept));
        while hour.front().is_some_and(|s| at_s - s.at_s > HOUR_S) {
            hour.pop_front();
        }
        true
    }

    /// Keep a level's spectrum, `row_s` of the stream long, in the
    /// history's newest row. A band too wide for [`HISTORY_BYTES`] at a row
    /// a level has its levels averaged a few to a row, so the history keeps
    /// its bin and its length and gives up time detail. Rows of another
    /// width or length (the radio's rate changed) start the history again.
    fn keep(&mut self, spectrum: &[f32], row_s: f64) {
        let levels_kept = HISTORY_S / row_s;
        let bytes = levels_kept * std::mem::size_of_val(spectrum) as f64;
        let per_row = ((bytes / HISTORY_BYTES).ceil() as usize).max(1);
        let row_s = row_s * per_row as f64;
        let h = &mut self.history;
        if h.row_s != row_s || h.rows.front().is_some_and(|r| r.len() != spectrum.len()) {
            *h = BandHistory {
                row_s,
                rows: Arc::default(),
            };
            self.averaging = None;
        }
        let row = if per_row == 1 {
            spectrum.to_vec()
        } else {
            let (sum, n) = self
                .averaging
                .get_or_insert_with(|| (vec![0.0; spectrum.len()], 0));
            for (s, &v) in sum.iter_mut().zip(spectrum) {
                *s += 10f64.powf(f64::from(v) / 10.0);
            }
            *n += 1;
            if *n < per_row {
                return;
            }
            let (sum, n) = self.averaging.take().unwrap_or_default();
            sum.iter()
                .map(|p| (10.0 * (p / n.max(1) as f64).max(1e-20).log10()) as f32)
                .collect()
        };
        // A copy only while the state still holds the last one.
        let rows = Arc::make_mut(&mut h.rows);
        rows.push_back(row);
        while rows.len() as f64 * row_s > HISTORY_S {
            rows.pop_front();
        }
    }
}

/// What an amateur band's watch carries from one level to the next.
struct SsbWatch {
    finder: VoiceFinder,
    row_len: usize,
    beacon: Option<BeaconTrack>,
    listened_two: std::collections::VecDeque<(f64, f64)>,
    listened_of: Option<u64>,
    /// The host's clock when the stream's clock was at nought, Unix
    /// seconds: what a level is dated by against the beacons' rotation.
    wall0_s: Option<f64>,
}

/// What an amateur band's level comes to, worked out with no lock held.
struct Voices {
    signals: Vec<Signal>,
    floor: Vec<f32>,
    listened_two: std::collections::VecDeque<(f64, f64)>,
    beacon: Option<BeaconHeard>,
    window: (f64, f64),
    /// The first bin's frequency and a bin's width, Hz.
    grid: (f64, f64),
    visit: Visit,
    /// The strongest voice, to land on.
    land: Option<u64>,
    /// No voice was found in time to land on.
    land_given_up: bool,
}

/// The sideband a listener in `mode` hears voices in; None for any other
/// mode.
fn sideband_of(mode: ListenMode) -> Option<Sideband> {
    match mode {
        ListenMode::Lsb => Some(Sideband::Lower),
        ListenMode::Usb => Some(Sideband::Upper),
        _ => None,
    }
}

impl Session {
    /// The voices of an amateur band's level, the listened channel, the
    /// beacon, the visit, and where to land.
    fn voices(
        &mut self,
        asked: &Asked,
        levels: &super::Levels,
        centre_hz: f64,
        rate_hz: f64,
        bin_hz: f64,
        at_s: f64,
    ) -> Option<Voices> {
        let span = ssb_watched(asked.band, asked.position)?;
        let (lo, hi) = usable_span(centre_hz, rate_hz);
        let window = (
            (span.segment.lo_hz as f64).max(lo),
            (span.segment.hi_hz as f64).min(hi),
        );
        let row = &levels.spectrum_dbfs;
        let n = row.len();
        if n == 0 {
            return None;
        }
        let row_lo_hz = self.spec_mid_hz - ((n - 1) / 2) as f64 * bin_hz;
        let sideband = asked
            .listened_mode
            .and_then(sideband_of)
            .unwrap_or(match asked.band.mode {
                crate::signal::listen::settings::Demodulation::Lsb => Sideband::Lower,
                _ => Sideband::Upper,
            });
        let st = match &mut self.ssb {
            Some(st) if st.row_len == n => st,
            slot => slot.insert(SsbWatch {
                finder: VoiceFinder::new(row_lo_hz, bin_hz, n, sideband),
                row_len: n,
                beacon: None,
                listened_two: std::collections::VecDeque::new(),
                listened_of: None,
                wall0_s: None,
            }),
        };
        st.finder.set_sideband(sideband);
        st.finder.push(row, at_s);
        let floor = st.finder.floor();
        let bin_of = |hz: f64| ((hz - row_lo_hz) / bin_hz).round();
        // dB over the floor, averaged over the bins from `a` to `b` Hz.
        let over = |a: f64, b: f64| -> Option<f64> {
            let (i, j) = (bin_of(a).max(0.0) as usize, bin_of(b).min(n as f64 - 1.0));
            if j < 0.0 || (i as f64) > j {
                return None;
            }
            let k = (i..=j as usize)
                .map(|i| 10f64.powf(f64::from(row[i] - floor[i]) / 10.0))
                .collect::<Vec<_>>();
            Some(10.0 * (k.iter().sum::<f64>() / k.len() as f64).log10())
        };

        let listened = asked
            .listened_hz
            .filter(|&hz| (window.0..=window.1).contains(&(hz as f64)));
        if listened != st.listened_of {
            st.listened_two.clear();
            st.listened_of = listened;
        }
        if let Some(hz) = listened {
            let hz = hz as f64;
            let (a, b) = match sideband {
                Sideband::Upper => (hz + VOICE_LO_HZ, hz + VOICE_HI_HZ),
                Sideband::Lower => (hz - VOICE_HI_HZ, hz - VOICE_LO_HZ),
            };
            if let Some(db) = over(a, b) {
                keep_last(&mut st.listened_two, at_s, db, TWO_MINUTES_S);
            }
        }

        let held = span
            .beacon_hz
            .filter(|&b| (lo..=hi).contains(&(b as f64)) && bin_of(b as f64) >= 0.0);
        match held {
            Some(freq) => {
                let wall0 = *st.wall0_s.get_or_insert_with(|| unix_s() - at_s);
                let f = freq as f64;
                let i = bin_of(f - BEACON_READ_HZ).max(0.0) as usize;
                let j = (bin_of(f + BEACON_READ_HZ) as usize).min(n - 1);
                let db = (i..=j)
                    .map(|i| f64::from(row[i] - floor[i]))
                    .fold(f64::MIN, f64::max);
                let track = st.beacon.get_or_insert_with(|| BeaconTrack::new(freq));
                track.push(wall0 + at_s, db);
            }
            None => st.beacon = None,
        }

        let signals: Vec<Signal> = st
            .finder
            .signals()
            .iter()
            .filter(|s| (window.0..=window.1).contains(&s.carrier_hz))
            .copied()
            .collect();
        let voices = signals.iter().filter(|s| s.kind == SignalKind::Voice);
        let land = (asked.land && at_s >= LAND_FROM_S)
            .then(|| {
                voices
                    .clone()
                    .max_by(|a, b| a.snr_db.total_cmp(&b.snr_db))
                    .map(|v| v.carrier_hz.round() as u64)
            })
            .flatten();
        Some(Voices {
            visit: Visit {
                heard: voices.count(),
                at: SystemTime::now(),
            },
            land,
            land_given_up: at_s >= LAND_WAIT_S,
            floor: floor.to_vec(),
            listened_two: st.listened_two.clone(),
            beacon: st.beacon.as_ref().map(|b| b.heard.clone()),
            window,
            grid: (row_lo_hz, bin_hz),
            signals,
        })
    }
}

/// How many of the last turns heard the clock is read from.
const STARTS_KEPT: usize = 9;

/// A beacon frequency followed turn by turn.
struct BeaconTrack {
    /// The turn being heard: the beacon and when it began, by the host.
    turn: Option<(usize, i64)>,
    /// Its levels: seconds into it, dB over the floor.
    levels: Vec<(f64, f64)>,
    /// When the keying began in the last turns heard, seconds off the
    /// host's clock.
    starts: std::collections::VecDeque<f64>,
    heard: BeaconHeard,
}

impl BeaconTrack {
    fn new(freq_hz: u64) -> Self {
        Self {
            turn: None,
            levels: Vec::new(),
            starts: std::collections::VecDeque::new(),
            heard: BeaconHeard {
                freq_hz,
                ..BeaconHeard::default()
            },
        }
    }

    /// The level `db` over the floor at `utc_s`, Unix seconds by the host.
    fn push(&mut self, utc_s: f64, db: f64) {
        let Some(turn) = ncdxf::sending(self.heard.freq_hz, utc_s.floor() as i64) else {
            return;
        };
        if self.turn != Some(turn) {
            self.close();
            self.turn = Some(turn);
        }
        self.levels.push((utc_s - turn.1 as f64, db));
    }

    /// The turn is over: when its call began and the dashes after it. A
    /// turn heard only in part says neither; one whose call was not heard
    /// beginning has no dash of its own.
    fn close(&mut self) {
        let Some((beacon, start)) = self.turn.take() else {
            return;
        };
        let levels = std::mem::take(&mut self.levels);
        let slot = ncdxf::SLOT_S as f64;
        let whole = levels.first().is_some_and(|l| l.0 <= 1.0)
            && levels.last().is_some_and(|l| l.0 >= slot - 1.0);
        if !whole {
            return;
        }
        let call = keying_start(&levels);
        let own = call.map_or(&levels[..0], |k| {
            &levels[levels.iter().position(|l| l.0 >= k).unwrap_or(levels.len())..]
        });
        self.heard.slots.insert(beacon, (start, dashes(own)));
        if let Some(k) = call {
            let off = if k > slot / 2.0 { k - slot } else { k };
            self.starts.push_back(off);
            while self.starts.len() > STARTS_KEPT {
                self.starts.pop_front();
            }
            let mut sorted: Vec<f64> = self.starts.iter().copied().collect();
            sorted.sort_by(f64::total_cmp);
            self.heard.clock_off_s = Some(sorted[sorted.len() / 2]);
        }
    }
}

/// The strongest channel a station is heard on; None with none heard.
fn strongest(snr: &[Option<f64>]) -> Option<usize> {
    snr.iter()
        .enumerate()
        .filter_map(|(i, s)| s.filter(|&s| s >= CARRIER_HEARD_DB).map(|s| (i, s)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Where a shortwave watch puts the listener: on the strongest carrier
/// heard; with none heard, on the first broadcast on the air aimed at where
/// the listener is, on a channel the radio holds; with neither, nowhere.
pub(crate) fn landing(
    snr: &[Option<f64>],
    heard: &[bool],
    on_air: &[&Broadcast],
    position: Option<(f64, f64)>,
    channels: &[crate::signal::listen::bands::Channel],
) -> Option<usize> {
    let strongest = (0..heard.len()).filter(|&i| heard[i]).max_by(|&a, &b| {
        let s = |i: usize| snr.get(i).copied().flatten().unwrap_or(f64::MIN);
        s(a).total_cmp(&s(b))
    });
    if strongest.is_some() {
        return strongest;
    }
    let (lat, lon) = position?;
    on_air
        .iter()
        .filter(|b| crate::sked::aims_at(b.target, lat, lon))
        .find_map(|b| {
            let hz = (f64::from(b.khz) * 1e3).round() as u64;
            channels
                .iter()
                .position(|c| c.hz == hz)
                .filter(|&i| snr.get(i).copied().flatten().is_some())
        })
}

/// A carrier's raster bin, Hz: fine enough to tell a carrier from the
/// sidebands 5 kHz off it.
const CARRIER_BIN_HZ: f64 = 250.0;
/// A channel of voice's bin, Hz.
const CHANNEL_BIN_HZ: f64 = 1_000.0;

/// The band as the band watch takes it: a shortwave band by its carriers,
/// any other by its channels.
fn spec_of(band: &'static Band) -> Option<BandSpec> {
    let (lo_hz, hi_hz) = band.edges()?;
    let shortwave = !pieces(band).is_empty();
    Some(BandSpec {
        lo_hz,
        hi_hz,
        channels_hz: band.channels().iter().map(|c| c.hz as f64).collect(),
        channel_width_hz: band.bandwidth_hz,
        bin_hz: if shortwave {
            CARRIER_BIN_HZ
        } else {
            CHANNEL_BIN_HZ
        },
        measure: if shortwave {
            Measure::Carrier
        } else {
            Measure::Channel
        },
    })
}

/// An airport's desk as the band watch takes it: its frequencies as the
/// channels, measured over the aviation band's width, the band's edges the
/// lowest and highest of them the radio holds (all of them, when it holds
/// none). A frequency that is no channel is placed where no span reaches.
fn spec_of_desk(desk: &Desk, centre_hz: f64, rate_hz: f64) -> Option<BandSpec> {
    let air = crate::signal::listen::bands::band("aviation")?;
    let held = airports::inside(desk, centre_hz, rate_hz);
    let all: Vec<f64> = desk
        .freqs
        .iter()
        .filter_map(|f| f.hz.map(|h| h as f64))
        .collect();
    let mut kept: Vec<f64> = desk
        .freqs
        .iter()
        .zip(&held)
        .filter(|(_, h)| **h)
        .filter_map(|(f, _)| f.hz.map(|h| h as f64))
        .collect();
    if kept.is_empty() {
        kept = all;
    }
    let lo_hz = kept.iter().copied().fold(f64::INFINITY, f64::min);
    let hi_hz = kept.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !lo_hz.is_finite() {
        return None;
    }
    Some(BandSpec {
        lo_hz,
        hi_hz,
        channels_hz: desk
            .freqs
            .iter()
            .map(|f| f.hz.map_or(f64::INFINITY, |h| h as f64))
            .collect(),
        channel_width_hz: air.bandwidth_hz,
        bin_hz: CHANNEL_BIN_HZ,
        measure: Measure::Channel,
    })
}

/// Where the radio sits to watch `band` at `rate_hz`.
pub fn centre_for_band(band: &'static Band, rate_hz: f64) -> Option<f64> {
    let (lo, hi) = band.edges()?;
    Some(watch_centre_hz(lo, hi, rate_hz))
}

/// An amateur band's bin, Hz: fine enough to place a voice's edge to
/// 100 Hz and to see a beacon's dashes on their own.
const SSB_BIN_HZ: f64 = 50.0;
/// How far either side of the beacon frequency is watched, Hz.
const BEACON_SPAN_HZ: f64 = 500.0;
/// How near the beacon frequency its keying is read, Hz.
const BEACON_READ_HZ: f64 = 50.0;
/// When the watch lands on the strongest voice, seconds of the stream:
/// not before the finder has had the time to list every voice on the air
/// (its floor settled and each standing a second), and not after the
/// listener has waited long enough on where the command put it.
const LAND_FROM_S: f64 = 4.0;
const LAND_WAIT_S: f64 = 10.0;
/// Where a single sideband voice sits from its suppressed carrier, Hz.
const VOICE_LO_HZ: f64 = 300.0;
const VOICE_HI_HZ: f64 = 2_700.0;

/// Whether `band` is one of the amateur SSB bands.
pub fn is_ssb(band: &Band) -> bool {
    bandplan::phone(band.id, Region::One).is_some()
}

/// What an amateur band's watch covers.
#[derive(Clone, Copy, Debug)]
pub struct SsbSpan {
    /// The voice segment: the Region's, or every Region's with none known.
    pub segment: Segment,
    /// The Region's marks; none with no Region known.
    pub marks: &'static [Mark],
    /// The band's beacon frequency, when it has one.
    pub beacon_hz: Option<u64>,
    /// From the lower of the segment and the beacon to the higher, Hz.
    pub lo_hz: f64,
    pub hi_hz: f64,
}

/// What watching `band` covers for a station at `position`.
pub fn ssb_watched(band: &Band, position: Option<(f64, f64)>) -> Option<SsbSpan> {
    let region = position.map(|(lat, lon)| itu::region(lat, lon));
    let segment = match region {
        Some(r) => bandplan::phone(band.id, r)?,
        None => bandplan::widest(band.id)?,
    };
    let marks = region.map_or(&[][..], |r| bandplan::marks(band.id, r));
    let (band_lo, band_hi) = bandplan::band_edges(band.id, region.unwrap_or(Region::One))?;
    let beacon_hz = ncdxf::FREQS_HZ
        .iter()
        .copied()
        .find(|f| (band_lo..=band_hi).contains(f));
    let (mut lo_hz, mut hi_hz) = (segment.lo_hz as f64, segment.hi_hz as f64);
    if let Some(b) = beacon_hz {
        lo_hz = lo_hz.min(b as f64 - BEACON_SPAN_HZ);
        hi_hz = hi_hz.max(b as f64 + BEACON_SPAN_HZ);
    }
    Some(SsbSpan {
        segment,
        marks,
        beacon_hz,
        lo_hz,
        hi_hz,
    })
}

/// The least an amateur band's low edge keeps from the radio's DC, Hz:
/// past the HF+'s LO, which its library puts 5 kHz off the centre, and
/// past the skirt of its leak.
const SSB_MIN_DC_CLEARANCE_HZ: f64 = 20_000.0;

/// Where the radio sits to watch `lo_hz` to `hi_hz` at `rate_hz`: under
/// it, clear of DC. A radio too narrow for the band and the band watch's
/// full clearance gives up clearance first, down to
/// [`SSB_MIN_DC_CLEARANCE_HZ`] (a voice's bins are 50 Hz, and DC spoils a
/// handful of them, not 100 kHz); then the band's top, keeping the low
/// part, where the beacon and the long-distance calls are; and with not
/// even that room, DC goes over the low part.
pub fn ssb_centre_hz(lo_hz: f64, hi_hz: f64, rate_hz: f64) -> f64 {
    let usable = USABLE_SPAN * rate_hz / 2.0;
    let room = usable - SSB_MIN_DC_CLEARANCE_HZ;
    if room <= 0.0 {
        return watch_centre_hz(lo_hz, hi_hz.min(lo_hz + 2.0 * usable), rate_hz);
    }
    let hi = hi_hz.min(lo_hz + room);
    lo_hz - (usable - (hi - lo_hz)).min(BELOW_HZ)
}

/// The radio's usable span around `centre_hz`, Hz.
fn usable_span(centre_hz: f64, rate_hz: f64) -> (f64, f64) {
    let usable = USABLE_SPAN * rate_hz / 2.0;
    (centre_hz - usable, centre_hz + usable)
}

/// An amateur band as the band watch takes it: what it covers, as far as
/// the radio's usable span holds it, with no channels.
fn spec_of_ssb(
    band: &'static Band,
    position: Option<(f64, f64)>,
    centre_hz: f64,
    rate_hz: f64,
) -> Option<BandSpec> {
    let span = ssb_watched(band, position)?;
    let (lo, hi) = usable_span(centre_hz, rate_hz);
    let (lo_hz, hi_hz) = (span.lo_hz.max(lo), span.hi_hz.min(hi));
    (hi_hz > lo_hz).then(|| BandSpec {
        lo_hz,
        hi_hz,
        channels_hz: Vec::new(),
        channel_width_hz: band.bandwidth_hz,
        bin_hz: SSB_BIN_HZ,
        measure: Measure::Channel,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::signal::listen::{Deemphasis, ListenMode, SquelchKind};
    use crate::state::listen::ListenTuning;
    use num_complex::Complex;
    use std::f64::consts::TAU;

    const RATE: f64 = 1_000_000.0;
    const CENTRE: u64 = 445_800_000;
    const PAIRS: usize = 50_000;

    fn geometry() -> SampleGeometry {
        SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 32768.0,
            converter_bits: None,
        }
    }

    /// Noise, and a carrier at `hz` from `from` to `to` seconds.
    fn air(centre: u64, hz: f64, from: f64, to: f64, secs: f64) -> Vec<Complex<f32>> {
        let n = (secs * RATE) as usize;
        let mut rng = crate::signal::dsp::testkit::Rng::new(7);
        let noise = rng.noise(n, 1e-6);
        let off = hz - centre as f64;
        noise
            .into_iter()
            .enumerate()
            .map(|(i, z)| {
                let t = i as f64 / RATE;
                if t >= from && t < to {
                    z + Complex::from_polar(0.05, (TAU * off * t) as f32)
                } else {
                    z
                }
            })
            .collect()
    }

    fn blocks(iq: &[Complex<f32>], centre: u64) -> Vec<StreamBlock> {
        iq.chunks(PAIRS)
            .enumerate()
            .map(|(n, c)| StreamBlock {
                seq: n as u64,
                gap_before: false,
                bytes: c
                    .iter()
                    .flat_map(|z| {
                        let q = |v: f32| ((v * 32767.0).round() as i16).to_le_bytes();
                        let (i, q2) = (q(z.re), q(z.im));
                        [i[0], i[1], q2[0], q2[1]]
                    })
                    .collect(),
                first_pair: (n * PAIRS) as u64,
                centre_hz: centre,
                rate_hz: RATE,
            })
            .collect()
    }

    fn watching(centre: u64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.radio.frequency = centre;
        m.radio.config_sample_rate = RATE;
        m.watch.watch(crate::signal::listen::bands::band("pmr446"));
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz: 446_006_250,
            bandwidth_hz: 12_500.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    fn run(m: SdrMetrics, bs: &[StreamBlock]) -> SdrMetrics {
        let state = Mutex::new(m);
        let mut session = Session::new(geometry());
        for b in bs {
            session.block(b, &state);
        }
        state.into_inner().unwrap()
    }

    const AIR_CENTRE: u64 = 119_200_000;

    fn tile(kind: &str, hz: u64, broadcast: bool) -> crate::sked::airports::Freq {
        crate::sked::airports::Freq {
            kind: kind.to_string(),
            description: String::new(),
            listed_mhz: hz as f64 / 1e6,
            hz: Some(hz),
            broadcast,
        }
    }

    /// A desk of three: ground, an ATIS and the tower, the listener on the
    /// ground.
    fn on_desk() -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.radio.frequency = AIR_CENTRE;
        m.radio.config_sample_rate = RATE;
        m.watch
            .watch_desk(Some(Arc::new(crate::sked::airports::Desk {
                ident: "XXAA",
                freqs: vec![
                    tile("GND", 119_100_000, false),
                    tile("ATIS", 119_250_000, true),
                    tile("TWR", 119_400_000, false),
                ],
            })));
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: 119_100_000,
            bandwidth_hz: 5_000.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    /// Noise, and carriers each at (Hz, from, to, amplitude).
    fn air_of(centre: u64, carriers: &[(f64, f64, f64, f32)], secs: f64) -> Vec<Complex<f32>> {
        let n = (secs * RATE) as usize;
        let mut rng = crate::signal::dsp::testkit::Rng::new(7);
        let mut iq = rng.noise(n, 1e-6);
        for &(hz, from, to, a) in carriers {
            let off = hz - centre as f64;
            for (i, z) in iq.iter_mut().enumerate() {
                let t = i as f64 / RATE;
                if t >= from && t < to {
                    *z += Complex::from_polar(a, (TAU * off * t) as f32);
                }
            }
        }
        iq
    }

    /// An amateur band watched with the radio at `centre`, the listener
    /// put on 14 125 kHz in USB and to land.
    fn on_ssb(id: &str, centre: u64) -> SdrMetrics {
        let mut m = SdrMetrics::fixture();
        m.radio.frequency = centre;
        m.radio.config_sample_rate = RATE;
        m.watch.watch(crate::signal::listen::bands::band(id));
        m.watch.follow = FollowMode::Lock;
        m.watch.land = true;
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Usb,
            hz: 14_125_000,
            bandwidth_hz: 2_700.0,
            deemphasis: Deemphasis::Us50,
        });
        m
    }

    /// Noise; upper sideband voices at (suppressed carrier Hz, dB over the
    /// floor of 100 Hz), each a tone every 100 Hz from 300 to 2700 Hz over
    /// it, keyed on and off at about a syllable's rate; and steady carriers
    /// at (Hz, the same dB).
    fn ssb_air(
        centre: u64,
        voices: &[(f64, f64)],
        carriers: &[(f64, f64)],
        secs: f64,
    ) -> Vec<Complex<f32>> {
        let n = (secs * RATE) as usize;
        let mut rng = crate::signal::dsp::testkit::Rng::new(11);
        let mut iq = rng.noise(n, 1e-6);
        // The noise in 100 Hz, and the amplitude a tone needs to stand
        // `db` over it.
        let amp = |db: f64| (1e-6 * 100.0 / RATE * 10f64.powf(db / 10.0)).sqrt();
        let mut tones: Vec<(f64, f64, Option<f64>)> = Vec::new();
        for (v, &(hz, db)) in voices.iter().enumerate() {
            for k in 0..25 {
                tones.push((hz + 300.0 + 100.0 * k as f64, amp(db), Some(v as f64 * 1.7)));
            }
        }
        for &(hz, db) in carriers {
            tones.push((hz, amp(db), None));
        }
        for (k, &(hz, a, keyed)) in tones.iter().enumerate() {
            let step = Complex::from_polar(1.0, TAU * (hz - centre as f64) / RATE);
            let mut z = Complex::from_polar(a, k as f64 * 2.4);
            for (i, s) in iq.iter_mut().enumerate() {
                let on = keyed.is_none_or(|seed| {
                    let t = i as f64 / RATE;
                    (TAU * 1.25 * t + seed).sin() > -0.3
                });
                if on {
                    *s += Complex::new(z.re as f32, z.im as f32);
                }
                z *= step;
            }
        }
        iq
    }

    #[test]
    fn the_listener_lands_on_the_strongest_voice() {
        let centre = 14_000_000;
        let iq = ssb_air(
            centre,
            &[(14_195_000.0, 30.0), (14_240_000.0, 25.0)],
            &[],
            5.0,
        );
        let m = run(on_ssb("ssb_20", centre), &blocks(&iq, centre));
        let voices: Vec<_> = m
            .watch
            .signals
            .iter()
            .filter(|s| s.kind == SignalKind::Voice)
            .collect();
        assert_eq!(voices.len(), 2, "{:?}", m.watch.signals);
        let landed = m.listen.tuning.unwrap().hz;
        assert!(landed.abs_diff(14_195_000) <= 100, "{landed}");
        assert!(!m.watch.land);
        assert_eq!(m.watch.beacon.map(|b| b.freq_hz), Some(14_100_000));
        assert!(!m.watch.floor.is_empty());
    }

    #[test]
    fn a_carrier_is_never_a_landing() {
        let centre = 14_000_000;
        let iq = ssb_air(centre, &[], &[(14_200_000.0, 30.0)], 5.0);
        let m = run(on_ssb("ssb_20", centre), &blocks(&iq, centre));
        assert!(
            m.watch
                .signals
                .iter()
                .any(|s| s.kind == SignalKind::Carrier),
            "{:?}",
            m.watch.signals
        );
        assert_eq!(m.listen.tuning.unwrap().hz, 14_125_000);
        assert!(m.watch.land, "still looking for a voice");
    }

    #[test]
    fn the_visit_counts_voices_not_carriers() {
        let centre = 14_000_000;
        let iq = ssb_air(
            centre,
            &[(14_240_000.0, 25.0)],
            &[(14_200_000.0, 30.0)],
            4.0,
        );
        let m = run(on_ssb("ssb_20", centre), &blocks(&iq, centre));
        assert_eq!(m.watch.visits.get("ssb_20").map(|v| v.heard), Some(1));
        assert_eq!(m.watch.signals.len(), 2, "{:?}", m.watch.signals);
    }

    /// **A narrow radio gives up DC clearance before the band**: at the
    /// HF+'s 768 kS/s, 20 m fits whole, 15 m all but its top few kHz and
    /// 2 m nearly four fifths (each 69 and 57 % before), the radio's DC at
    /// least 20 kHz under the low edge; a fast radio keeps its 100 kHz.
    #[test]
    fn a_narrow_radio_keeps_the_band_and_gives_up_clearance() {
        let fixture = SdrMetrics::fixture();
        let covered = |id: &str, rate: f64| {
            let band = crate::signal::listen::bands::band(id).unwrap();
            let span = ssb_watched(band, fixture.home.position()).unwrap();
            let centre = ssb_centre_hz(span.lo_hz, span.hi_hz, rate);
            let (lo, hi) = usable_span(centre, rate);
            let kept = (span.hi_hz.min(hi) - span.lo_hz.max(lo)) / (span.hi_hz - span.lo_hz);
            (kept, span.lo_hz - centre)
        };
        let (kept, clear) = covered("ssb_20", 768_000.0);
        assert!(kept > 0.999, "20 m: {kept}");
        assert!(clear >= SSB_MIN_DC_CLEARANCE_HZ, "20 m: {clear}");
        for (id, least) in [("ssb_15", 0.95), ("ssb_2", 0.78)] {
            let (kept, clear) = covered(id, 768_000.0);
            assert!(kept > least, "{id}: {kept}");
            assert!(
                (clear - SSB_MIN_DC_CLEARANCE_HZ).abs() < 1.0,
                "{id}: {clear}"
            );
        }
        let (kept, clear) = covered("ssb_20", 10_000_000.0);
        assert!(
            kept > 0.999 && clear >= super::super::DC_CLEARANCE_HZ,
            "{kept} {clear}"
        );
    }

    /// 10 m on a radio of 1 MS/s: the window ends where the usable span
    /// does, a voice past it is not listed, one inside it is.
    #[test]
    fn ten_metres_on_a_narrow_radio_keeps_the_window() {
        let band = crate::signal::listen::bands::band("ssb_10").unwrap();
        let fixture = SdrMetrics::fixture();
        let span = ssb_watched(band, fixture.home.position()).unwrap();
        let centre = ssb_centre_hz(span.lo_hz, span.hi_hz, RATE).round() as u64;
        let edge = centre as f64 + USABLE_SPAN * RATE / 2.0;
        let iq = ssb_air(
            centre,
            &[(edge - 60_000.0, 25.0), (edge + 50_000.0, 25.0)],
            &[],
            4.0,
        );
        let m = run(on_ssb("ssb_10", centre), &blocks(&iq, centre));
        let (lo, hi) = m.watch.window.expect("a window");
        assert!(hi < 29_000_000.0 && (hi - edge).abs() < 1.0, "{lo}..{hi}");
        assert!(
            m.watch.signals.iter().all(|s| s.carrier_hz <= hi),
            "{:?}",
            m.watch.signals
        );
        assert_eq!(m.watch.signals.len(), 1, "{:?}", m.watch.signals);
        // The history's rows lie where the grid says: its first bin at
        // the span's low edge, its last at the window's high one.
        let (first, bin) = m.watch.grid.expect("a grid");
        assert!(bin > 0.0 && bin <= SSB_BIN_HZ, "{bin}");
        let bins = m.watch.history.as_ref().unwrap().rows.back().unwrap().len();
        let last = first + (bins - 1) as f64 * bin;
        assert!((first - span.lo_hz).abs() <= bin, "{first} {}", span.lo_hz);
        assert!((last - hi).abs() <= bin, "{last} {hi}");
    }

    /// The radio moved up so that 14 100 kHz is out of its span: no beacon,
    /// and the window starts where the span does.
    #[test]
    fn the_beacon_is_absent_outside_the_window() {
        let centre = 14_600_000;
        let iq = ssb_air(centre, &[], &[], 1.0);
        let m = run(on_ssb("ssb_20", centre), &blocks(&iq, centre));
        assert_eq!(m.watch.beacon, None);
        let (lo, _) = m.watch.window.expect("a window");
        assert_eq!(lo, centre as f64 - USABLE_SPAN * RATE / 2.0);
    }

    /// 900 kHz of 10 m at 50 Hz would be 43 MB a minute: two levels are
    /// averaged to a row, the bin kept, the history under its budget.
    /// **What watching a voice segment costs**, as a share of one core per
    /// second of input: the band watch with the voice finder, the history
    /// and the scan's counts, on 20 m at the HF+'s top rates and on 2 m at
    /// a HackRF's 10 MS/s. Ten seconds of noise with three keyed voices and
    /// a carrier, sent as the radio sends it. Run in a release build:
    /// `cargo test -p monas --release ssb_watch_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ssb_watch_costs_this_much_per_second_of_input() {
        for (id, centre, rate, voices) in [
            (
                "ssb_20",
                14_200_000u64,
                768_000.0,
                [14_160_000.0, 14_195_000.0, 14_240_000.0],
            ),
            (
                "ssb_20",
                14_200_000,
                912_000.0,
                [14_160_000.0, 14_195_000.0, 14_240_000.0],
            ),
            (
                "ssb_2",
                144_300_000,
                10_000_000.0,
                [144_250_000.0, 144_300_000.0, 144_330_000.0],
            ),
        ] {
            let mut m = on_ssb(id, centre);
            m.radio.config_sample_rate = rate;
            m.listen.tuning.as_mut().unwrap().hz = voices[1] as u64;
            let state = Mutex::new(m);
            let mut session = Session::new(geometry());
            // One second of air, sent ten times over as one stream.
            let n = rate as usize;
            let mut rng = crate::signal::dsp::testkit::Rng::new(3);
            let mut iq = rng.noise(n, 1e-6);
            let amp = (1e-6 * 100.0 / rate * 1e3).sqrt();
            for (v, &hz) in voices.iter().enumerate() {
                for k in 0..25 {
                    let off = hz + 300.0 + 100.0 * k as f64 - centre as f64;
                    let step = Complex::from_polar(1.0, TAU * off / rate);
                    let mut z = Complex::from_polar(amp, k as f64 * 2.4);
                    for (i, s) in iq.iter_mut().enumerate() {
                        let t = i as f64 / rate;
                        if (TAU * 1.25 * t + v as f64 * 1.7).sin() > -0.3 {
                            *s += Complex::new(z.re as f32, z.im as f32);
                        }
                        z *= step;
                    }
                }
            }
            let bytes: Vec<u8> = iq
                .iter()
                .flat_map(|z| {
                    let q = |v: f32| ((v * 32767.0).round() as i16).to_le_bytes();
                    let (i, q2) = (q(z.re), q(z.im));
                    [i[0], i[1], q2[0], q2[1]]
                })
                .collect();
            let pairs = 65_536usize;
            let seconds = 10;
            let mut spent = 0.0;
            let mut seq = 0u64;
            for s in 0..seconds {
                for (k, c) in bytes.chunks(pairs * 4).enumerate() {
                    let b = StreamBlock {
                        seq,
                        gap_before: false,
                        bytes: c.to_vec(),
                        first_pair: (s * n + k * pairs) as u64,
                        centre_hz: centre,
                        rate_hz: rate,
                    };
                    seq += 1;
                    let started = std::time::Instant::now();
                    session.block(&b, &state);
                    spent += started.elapsed().as_secs_f64();
                }
            }
            let m = state.into_inner().unwrap();
            let found = m
                .watch
                .signals
                .iter()
                .filter(|s| s.kind == SignalKind::Voice)
                .count();
            eprintln!(
                "COST {id} at {:>8.0} S/s: {:.1} % of one core ({found} voices found)",
                rate,
                100.0 * spent / seconds as f64,
            );
        }
    }

    #[test]
    fn a_wide_band_keeps_its_history_under_its_budget() {
        let mut session = Session::new(geometry());
        for i in 0..1300 {
            let db = if i % 2 == 0 { -100.0 } else { -97.0 };
            session.keep(&vec![db; 18_000], 0.1);
        }
        let h = &session.history;
        assert!((h.row_s - 0.2).abs() < 1e-9, "{}", h.row_s);
        assert_eq!(h.rows.front().map(Vec::len), Some(18_000));
        assert!(h.rows.len() as f64 * 18_000.0 * 4.0 <= HISTORY_BYTES);
        // The mean power of -100 and -97 dB.
        let mean = 10.0 * ((1e-10 + 10f64.powf(-9.7)) / 2.0).log10();
        assert!(
            (f64::from(h.rows[0][0]) - mean).abs() < 0.01,
            "{}",
            h.rows[0][0]
        );
    }

    /// Six turns on 14 100 kHz, every beacon heard, keyed 2.4 s after the
    /// host's clock says each turn began, so each turn's last dash runs
    /// into the next: the clock is measured, and each turn by the host's
    /// clock holds only three dashes of its own (which is why a screen
    /// stops naming them once the clock is off).
    #[test]
    fn a_clock_two_seconds_off_is_measured() {
        // A whole number of three-minute cycles from 00:00 UTC.
        let base: i64 = 180 * 10_000_000;
        let mut keyed: Vec<(f64, f64)> = Vec::new();
        for turn in 0..7 {
            let mut t = (base + 10 * turn) as f64 + 2.4;
            for k in 0..14 {
                let len = if k % 3 == 0 { 0.165 } else { 0.055 };
                keyed.push((t, t + len));
                t += len + 0.11;
            }
            t += 0.4;
            for _ in 0..4 {
                keyed.push((t, t + 1.0));
                t += 1.3;
            }
        }
        let mut track = BeaconTrack::new(14_100_000);
        for i in 0..650 {
            let at = base as f64 + 0.05 + i as f64 * 0.1;
            let on = keyed.iter().any(|(a, b)| at >= *a && at < *b);
            track.push(at, if on { 25.0 } else { 0.0 });
        }
        let off = track.heard.clock_off_s.expect("measured");
        assert!((off - 2.4).abs() <= 0.2, "{off}");
        assert!(track.heard.slots.len() >= 5, "{:?}", track.heard.slots);
        assert!(
            track
                .heard
                .slots
                .values()
                .all(|s| s.1 == [true, true, true, false]),
            "{:?}",
            track.heard.slots
        );
    }

    #[test]
    fn a_desk_is_watched_by_its_own_frequencies() {
        let iq = air_of(AIR_CENTRE, &[(119_400_000.0, 0.5, 1.5, 0.05)], 2.0);
        let m = run(on_desk(), &blocks(&iq, AIR_CENTRE));
        let tracker = m.watch.tracker.expect("a log");
        assert_eq!(tracker.calls().len(), 1, "{:?}", tracker.calls());
        assert_eq!(tracker.calls()[0].channel, 2);
        let (_, levels) = m.watch.levels.expect("levels");
        assert_eq!(levels.channels.len(), 3);
        assert_eq!(m.listen.tuning.unwrap().hz, 119_400_000);
    }

    /// The listener's own frequency added to the desk mid-watch: the log
    /// starts again for the desk as it now is, and the new lane is heard.
    #[test]
    fn a_frequency_added_to_the_desk_is_watched_from_then_on() {
        let quiet = air_of(AIR_CENTRE, &[], 1.0);
        let state = Mutex::new(on_desk());
        let mut session = Session::new(geometry());
        for b in &blocks(&quiet, AIR_CENTRE) {
            session.block(b, &state);
        }
        {
            let mut m = state.lock().unwrap();
            let d = m.watch.desk.clone().unwrap();
            let own = crate::sked::airports::with_own(&d, 119.55, 119_550_000);
            m.watch.watch_desk(Some(Arc::new(own)));
        }
        let iq = air_of(AIR_CENTRE, &[(119_550_000.0, 0.5, 1.5, 0.05)], 2.0);
        let mut later = blocks(&iq, AIR_CENTRE);
        let next = session.last_seq + 1;
        for (k, b) in later.iter_mut().enumerate() {
            b.seq = next + k as u64;
            b.first_pair += session.next_pair.unwrap_or(0);
        }
        for b in &later {
            session.block(b, &state);
        }
        let m = state.lock().unwrap().clone();
        let (_, levels) = m.watch.levels.expect("levels");
        assert_eq!(levels.channels.len(), 4);
        let tracker = m.watch.tracker.expect("a log");
        assert!(
            tracker.calls().iter().any(|c| c.channel == 3),
            "{:?}",
            tracker.calls()
        );
    }

    #[test]
    fn the_follower_never_takes_a_broadcast() {
        let iq = air_of(
            AIR_CENTRE,
            &[
                (119_250_000.0, 0.0, 3.0, 0.05),
                (119_400_000.0, 1.5, 2.5, 0.05),
            ],
            3.0,
        );
        let mut m = on_desk();
        let mut seen = Vec::new();
        let state = Mutex::new(m.clone());
        let mut session = Session::new(geometry());
        for b in &blocks(&iq, AIR_CENTRE) {
            session.block(b, &state);
            seen.push(state.lock().unwrap().listen.tuning.unwrap().hz);
        }
        assert!(!seen.contains(&119_250_000), "followed the ATIS: {seen:?}");
        m = state.into_inner().unwrap();
        assert_eq!(m.listen.tuning.unwrap().hz, 119_400_000);
    }

    #[test]
    fn a_tie_goes_to_the_heavier_role() {
        // The ground and the tower open together, the ground the stronger.
        let iq = air_of(
            AIR_CENTRE,
            &[
                (119_100_000.0, 0.5, 2.0, 0.1),
                (119_400_000.0, 0.5, 2.0, 0.03),
            ],
            2.0,
        );
        let mut m = on_desk();
        m.listen.tuning.as_mut().unwrap().hz = 119_250_000;
        let m = run(m, &blocks(&iq, AIR_CENTRE));
        assert_eq!(m.listen.tuning.unwrap().hz, 119_400_000);
    }

    #[test]
    fn an_over_is_kept_with_a_margin_each_side() {
        let iq = air_of(AIR_CENTRE, &[(119_400_000.0, 0.5, 1.5, 0.05)], 2.5);
        let m = run(on_desk(), &blocks(&iq, AIR_CENTRE));
        let list = m.overs.list();
        assert_eq!(list.len(), 1, "{list:?}");
        let o = &list[0];
        assert_eq!((o.desk, o.channel, o.hz), ("XXAA", 2, 119_400_000));
        assert!(o.end_s.is_some() && !o.gap);
        // One second on the air, 0.3 s before and after, give or take a
        // level's tenth at each end.
        assert!((1.35..=1.85).contains(&o.sound_s), "{} s", o.sound_s);
        assert_eq!(
            m.overs.audio(o.id).unwrap().len() as f64,
            o.sound_s * 8_000.0
        );
    }

    #[test]
    fn an_atis_lane_is_recorded_too() {
        let iq = air_of(AIR_CENTRE, &[(119_250_000.0, 0.3, 1.2, 0.05)], 1.8);
        let m = run(on_desk(), &blocks(&iq, AIR_CENTRE));
        assert!(m.overs.list().iter().any(|o| o.channel == 1));
    }

    #[test]
    fn a_gap_closes_the_over_marked() {
        let iq = air_of(AIR_CENTRE, &[(119_400_000.0, 0.3, 2.0, 0.05)], 2.0);
        let mut bs = blocks(&iq, AIR_CENTRE);
        // Twenty blocks in, the feed loses two.
        bs.drain(20..22);
        let m = run(on_desk(), &bs);
        let list = m.overs.list();
        assert!(list.len() >= 2, "{list:?}");
        let first = list.last().unwrap();
        assert!(first.gap && first.end_s.is_some(), "{first:?}");
    }

    #[test]
    fn a_retune_closes_the_over_in_progress() {
        let iq = air_of(AIR_CENTRE, &[(119_400_000.0, 0.3, 2.0, 0.05)], 2.0);
        let mut bs = blocks(&iq, AIR_CENTRE);
        for b in bs.iter_mut().skip(20) {
            b.centre_hz = AIR_CENTRE + 10_000;
        }
        let m = run(on_desk(), &bs);
        let first = m.overs.list().last().cloned().expect("an over");
        assert!(first.gap && first.end_s.is_some(), "{first:?}");
    }

    #[test]
    fn a_band_with_no_desk_records_nothing() {
        let iq = air(CENTRE, 446_031_250.0, 0.5, 1.5, 2.0);
        let m = run(watching(CENTRE), &blocks(&iq, CENTRE));
        assert!(m.overs.list().is_empty());
    }

    #[test]
    fn a_keyed_channel_is_logged_and_followed() {
        let iq = air(CENTRE, 446_031_250.0, 1.0, 2.5, 3.0);
        let m = run(watching(CENTRE), &blocks(&iq, CENTRE));
        let tracker = m.watch.tracker.expect("a log");
        assert_eq!(tracker.calls().len(), 1, "{:?}", tracker.calls());
        let call = &tracker.calls()[0];
        assert_eq!(call.channel, 2);
        assert!((call.start_s() - 1.0).abs() < 0.25, "{}", call.start_s());
        assert_eq!(m.listen.tuning.unwrap().hz, 446_031_250);
        assert!(m.watch.levels.is_some());
    }

    /// A watch begun again (the screen left and come back to) starts a new
    /// log, even though the worker saw no block while nothing was watched.
    #[test]
    fn a_new_watch_of_the_same_band_starts_a_new_log() {
        let state = Mutex::new(watching(CENTRE));
        let mut session = Session::new(geometry());
        let iq = air(CENTRE, 446_031_250.0, 0.5, 1.5, 2.0);
        for b in &blocks(&iq, CENTRE) {
            session.block(b, &state);
        }
        {
            let mut m = state.lock().unwrap();
            assert_eq!(m.watch.tracker.as_ref().unwrap().calls().len(), 1);
            m.watch.watch(None);
            std::thread::sleep(std::time::Duration::from_millis(2));
            m.watch.watch(crate::signal::listen::bands::band("pmr446"));
        }
        let quiet = air(CENTRE, 446_031_250.0, 0.0, 0.0, 0.5);
        for b in &blocks(&quiet, CENTRE) {
            session.block(b, &state);
        }
        let m = state.into_inner().unwrap();
        assert!(m.watch.tracker.unwrap().calls().is_empty());
    }

    #[test]
    fn off_the_band_nothing_is_followed() {
        let centre = 433_920_000;
        let iq = air(centre, 433_950_000.0, 0.0, 1.0, 1.0);
        let m = run(watching(centre), &blocks(&iq, centre));
        let (_, levels) = m.watch.levels.expect("levels");
        assert!(levels.channels.iter().all(Option::is_none));
        assert_eq!(m.listen.tuning.unwrap().hz, 446_006_250);
        assert!(m.watch.tracker.unwrap().calls().is_empty());
    }

    #[test]
    fn the_squelch_off_lights_at_twelve_db() {
        let iq = air(CENTRE, 446_031_250.0, 0.0, 0.0, 0.5);
        let mut m = watching(CENTRE);
        m.listen.squelch = SquelchKind::Off;
        let m = run(m, &blocks(&iq, CENTRE));
        assert_eq!(m.watch.open_db, 12.0);
        assert!(m.watch.lit_at_default);
        let mut m = watching(CENTRE);
        m.listen.squelch = SquelchKind::Snr { open_db: 9.0 };
        let m = run(m, &blocks(&iq, CENTRE));
        assert_eq!(m.watch.open_db, 9.0);
        assert!(!m.watch.lit_at_default);
    }

    /// Every level is a row as it is measured, so the waterfall runs live,
    /// and the row says how long it covers.
    #[test]
    fn the_band_keeps_every_level_as_a_row() {
        let iq = air(CENTRE, 446_031_250.0, 0.0, 0.0, 2.0);
        let m = run(watching(CENTRE), &blocks(&iq, CENTRE));
        let history = m.watch.history.expect("history");
        assert!((history.row_s - 0.1).abs() < 0.005, "{}", history.row_s);
        let expected = (2.0 / history.row_s) as usize;
        assert!(
            history.rows.len().abs_diff(expected) <= 1,
            "{} rows of {expected}",
            history.rows.len()
        );
        let (_, levels) = m.watch.levels.unwrap();
        assert_eq!(history.rows.back(), Some(&levels.spectrum_dbfs));
        assert!(history
            .rows
            .iter()
            .all(|r| r.len() == levels.spectrum_dbfs.len()));
    }

    #[test]
    fn a_new_band_starts_a_new_log() {
        let iq = air(CENTRE, 446_031_250.0, 0.2, 0.6, 0.8);
        let bs = blocks(&iq, CENTRE);
        let state = Mutex::new(watching(CENTRE));
        let mut session = Session::new(geometry());
        for b in &bs {
            session.block(b, &state);
        }
        assert_eq!(
            state
                .lock()
                .unwrap()
                .watch
                .tracker
                .as_ref()
                .unwrap()
                .calls()
                .len(),
            1
        );
        state.lock().unwrap().watch.watch(None);
        session.block(&bs[0], &state);
        state
            .lock()
            .unwrap()
            .watch
            .watch(crate::signal::listen::bands::band("pmr446"));
        session.block(&bs[0], &state);
        let m = state.into_inner().unwrap();
        assert!(m.watch.tracker.is_none_or(|t| t.calls().is_empty()));
    }

    const SW_RATE: f64 = 912_000.0;

    /// Noise at the shortwave rate, a carrier at each `(hz, amplitude)`, and
    /// `dc` added to every sample as a radio's own offset.
    fn sw_air(centre: u64, carriers: &[(f64, f32)], dc: f32, secs: f64) -> Vec<Complex<f32>> {
        let n = (secs * SW_RATE) as usize;
        let mut rng = crate::signal::dsp::testkit::Rng::new(9);
        let mut x = rng.noise(n, 1e-6);
        for (i, z) in x.iter_mut().enumerate() {
            let t = i as f64 / SW_RATE;
            *z += Complex::new(dc, 0.0);
            for &(hz, a) in carriers {
                *z += Complex::from_polar(a, (TAU * (hz - centre as f64) * t) as f32);
            }
        }
        x
    }

    fn sw_blocks(iq: &[Complex<f32>], centre: u64) -> Vec<StreamBlock> {
        blocks(iq, centre)
            .into_iter()
            .map(|b| StreamBlock {
                rate_hz: SW_RATE,
                ..b
            })
            .collect()
    }

    fn sw_watching(id: &str) -> (SdrMetrics, u64) {
        let band = crate::signal::listen::bands::band(id).unwrap();
        let centre = centre_for_band(band, SW_RATE).unwrap().round() as u64;
        let mut m = SdrMetrics::fixture();
        m.radio.frequency = centre;
        m.radio.config_sample_rate = SW_RATE;
        m.watch.watch(Some(band));
        m.watch.follow = FollowMode::Lock;
        m.watch.land = true;
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Am,
            hz: band.start_hz,
            bandwidth_hz: 9_000.0,
            deemphasis: Deemphasis::Us50,
        });
        (m, centre)
    }

    #[test]
    fn the_listener_lands_on_the_strongest_and_the_visit_is_counted() {
        let (m, centre) = sw_watching("sw_41");
        let iq = sw_air(
            centre,
            &[(7_215_000.0, 0.02), (7_305_000.0, 0.01)],
            0.0,
            0.5,
        );
        let m = run(m, &sw_blocks(&iq, centre));
        assert_eq!(m.listen.tuning.unwrap().hz, 7_215_000);
        assert!(!m.watch.land, "landed once");
        assert_eq!(m.watch.visits.get("sw_41").map(|v| v.heard), Some(2));
        assert!(!m.watch.listened_minute.is_empty());
    }

    /// NOAA Weather Radio watched, the listener on its first channel.
    fn on_noaa() -> (SdrMetrics, u64) {
        let band = crate::signal::listen::bands::band("noaa").unwrap();
        let centre = centre_for_band(band, RATE).unwrap().round() as u64;
        let mut m = SdrMetrics::fixture();
        m.radio.frequency = centre;
        m.radio.config_sample_rate = RATE;
        m.watch.watch(Some(band));
        m.watch.follow = FollowMode::Lock;
        m.watch.land = true;
        m.listen.tuning = Some(ListenTuning {
            mode: ListenMode::Nfm,
            hz: band.start_hz,
            bandwidth_hz: band.bandwidth_hz,
            deemphasis: Deemphasis::Us50,
        });
        (m, centre)
    }

    #[test]
    fn a_band_that_never_stops_is_kept_second_by_second_and_opens_on_its_strongest() {
        let (m, centre) = on_noaa();
        let iq = air_of(
            centre,
            &[
                (162_475_000.0, 0.0, 9.0, 0.02),
                (162_525_000.0, 0.0, 9.0, 0.005),
            ],
            2.6,
        );
        let m = run(m, &blocks(&iq, centre));
        assert_eq!(m.listen.tuning.unwrap().hz, 162_475_000);
        assert!(!m.watch.land, "landed once");
        assert_eq!(m.watch.hour.len(), 2);
        let last = m.watch.hour.back().unwrap();
        assert!((1.9..2.4).contains(&last.at_s), "{}", last.at_s);
        let db = |i: usize| last.snr_db[i].expect("held");
        assert_eq!(last.snr_db.len(), 7);
        assert!((db(3) - db(5) - 12.0).abs() < 0.5, "{} {}", db(3), db(5));
        assert!(db(0) < 0.0, "nothing on it: {}", db(0));
        assert!(!last.spectrum_dbfs.is_empty());
    }

    /// An alert on a channel nobody listens to is read off the radio's own
    /// samples, with a louder station beside it and a block lost in the
    /// message.
    #[test]
    fn an_alert_on_a_channel_not_listened_to_is_read_and_kept() {
        const HEADER: &str = "ZCZC-WXR-TOR-017143-017179+0045-0011830-KILX/NWS-";
        const SOUND_HZ: f64 = 24_000.0;
        let (m, centre) = on_noaa();
        let sound = crate::signal::same::testing::alert(HEADER, 1.0, SOUND_HZ);
        let secs = sound.len() as f64 / SOUND_HZ;
        let mut iq = air_of(centre, &[(162_475_000.0, 0.0, 99.0, 0.02)], secs);
        let step = TAU * (162_525_000.0 - centre as f64) / RATE;
        let mut phase = 0.0;
        for (i, z) in iq.iter_mut().enumerate() {
            let v = sound[((i as f64 / RATE * SOUND_HZ) as usize).min(sound.len() - 1)];
            phase = (phase + step + TAU * 4_000.0 * f64::from(v) / RATE).rem_euclid(TAU);
            *z += Complex::from_polar(0.002, phase as f32);
        }
        let mut bs = blocks(&iq, centre);
        // In the alarm.
        bs.remove(bs.len() * 3 / 5);
        let m = run(m, &bs);
        assert_eq!(m.listen.tuning.unwrap().hz, 162_475_000);
        let list = m.alerts.list();
        assert_eq!(list.len(), 1, "{list:?}");
        let a = &list[0];
        assert_eq!((a.hz, a.channel, a.gap), (162_525_000, 5, true));
        assert_eq!(a.message.as_ref().unwrap().text, HEADER);
        assert_eq!(a.end, Some(crate::state::alerts::AlertEnd::Heard));
        assert!(a.sound_s > 10.0, "{}", a.sound_s);
    }

    /// Every channel busy all the time, as they never are on a band of
    /// conversations: the floor is still found between them.
    #[test]
    fn seven_busy_channels_are_each_measured_right() {
        let (m, centre) = on_noaa();
        let given = [22.0, 14.0, 28.0, 40.0, 12.0, 33.0, 18.0];
        let mut iq = air_of(centre, &[], 1.5);
        for (ch, &db) in given.iter().enumerate() {
            // The noise in 16 kHz, and the FM signal `db` over it: voice
            // tones at 5 kHz of deviation together.
            let a = (1e-6 * 16_000.0 / RATE * 10f64.powf(db / 10.0)).sqrt() as f32;
            let off = 162_400_000.0 + 25_000.0 * ch as f64 - centre as f64;
            for (i, z) in iq.iter_mut().enumerate() {
                let t = i as f64 / RATE + ch as f64 * 0.37;
                let fm: f64 = [(410.0, 2_000.0), (970.0, 2_000.0), (2_300.0, 1_000.0)]
                    .iter()
                    .map(|&(f, dev)| dev / f * (TAU * f * t).sin())
                    .sum();
                *z += Complex::from_polar(a, ((TAU * off * t) + fm).rem_euclid(TAU) as f32);
            }
        }
        let m = run(m, &blocks(&iq, centre));
        let last = m.watch.hour.back().expect("a second");
        for (ch, &db) in given.iter().enumerate() {
            let got = last.snr_db[ch].expect("held");
            assert!((got - db).abs() < 1.0, "channel {}: {got} for {db}", ch + 1);
        }
    }

    /// An aerial plugged in later still opens on the strongest.
    #[test]
    fn with_no_station_heard_the_listener_waits_where_it_is() {
        let (m, centre) = on_noaa();
        let m = run(m, &blocks(&air_of(centre, &[], 1.5), centre));
        assert_eq!(m.listen.tuning.unwrap().hz, 162_400_000);
        assert!(m.watch.land);
    }

    /// A second the stream broke in is not kept as a whole one.
    #[test]
    fn a_broken_second_is_a_hole_not_a_short_average() {
        let (m, centre) = on_noaa();
        let mut bs = blocks(&air_of(centre, &[], 3.3), centre);
        // Half a second lost, one and a half in.
        bs.drain(30..40);
        let m = run(m, &bs);
        let at: Vec<f64> = m.watch.hour.iter().map(|s| s.at_s).collect();
        assert_eq!(at.len(), 2, "{at:?}");
        assert!(at[1] >= 3.0 - 0.1 && at[1] - at[0] > 1.5, "{at:?}");
    }

    #[test]
    fn a_band_of_conversations_keeps_no_hour() {
        let centre = 445_600_000;
        let m = run(watching(centre), &blocks(&air_of(centre, &[], 1.5), centre));
        assert!(m.watch.levels.is_some() && m.watch.hour.is_empty());
    }

    #[test]
    fn a_carrier_on_the_radios_dc_is_not_counted() {
        // 19 m is wider than the radio keeps clear of DC: it sits on the
        // band's middle, and its own offset there is no station.
        let (m, centre) = sw_watching("sw_19");
        assert_eq!(centre, 15_450_000);
        let iq = sw_air(centre, &[], 0.05, 0.5);
        let m = run(m, &sw_blocks(&iq, centre));
        assert_eq!(m.watch.visits.get("sw_19").map(|v| v.heard), Some(0));
        let middle = m
            .watch
            .band
            .unwrap()
            .channels()
            .iter()
            .position(|c| c.hz == centre);
        assert_eq!(m.watch.carriers[middle.unwrap()], Carrier::OnDc);
        assert_eq!(m.listen.tuning.unwrap().hz, 15_100_000, "nowhere to land");
    }

    fn broadcast(khz: f32, target: &'static str) -> crate::sked::Broadcast {
        crate::sked::Broadcast {
            khz,
            start_min: 0,
            end_min: 1440,
            days: crate::sked::Days::Every,
            from: None,
            until: None,
            country: "ROU",
            station: "A Station",
            language: "English",
            target,
            site: None,
        }
    }

    #[test]
    fn with_nothing_heard_it_lands_on_a_broadcast_aimed_here() {
        let band = crate::signal::listen::bands::band("sw_41").unwrap();
        let channels = band.channels();
        let none: Vec<bool> = vec![false; channels.len()];
        let quiet: Vec<Option<f64>> = vec![Some(0.0); channels.len()];
        let (far, near) = (broadcast(7_220.0, "FE"), broadcast(7_325.0, "Eu"));
        let on = [&far, &near];
        let vienna = Some((48.21, 16.37));
        let at = |khz: u64| channels.iter().position(|c| c.hz == khz * 1000);
        assert_eq!(landing(&quiet, &none, &on, vienna, channels), at(7_325));
        assert_eq!(
            landing(&quiet, &none, &on, None, channels),
            None,
            "no place, nothing aimed"
        );
        let mut heard = none.clone();
        heard[at(7_400).unwrap()] = true;
        let snr: Vec<Option<f64>> = (0..channels.len())
            .map(|i| heard[i].then_some(25.0))
            .collect();
        assert_eq!(
            landing(&snr, &heard, &on, vienna, channels),
            at(7_400),
            "heard first"
        );
    }

    /// The lanes are told the band's noise: without it the noise reduction
    /// takes a strong carrier's own skirts for noise, and a pause on the
    /// over kept is a buzz at -31 dBFS.
    #[test]
    fn a_strong_overs_pause_is_kept_silent() {
        let mut iq = vec![Complex::new(0.0f32, 0.0); (5.0 * RATE) as usize];
        let noise = monas_dsp::testkit::Rng::new(5).noise(iq.len(), 1e-7);
        for (n, (z, w)) in iq.iter_mut().zip(&noise).enumerate() {
            let t = n as f64 / RATE;
            let on = if (0.5..4.5).contains(&t) { 0.05 } else { 0.0 };
            let turn = std::f64::consts::TAU * ((119_400_000.0 - AIR_CENTRE as f64) * t).fract();
            *z = w + Complex::from_polar(on, turn as f32);
        }
        let m = run(on_desk(), &blocks(&iq, AIR_CENTRE));
        let list = m.overs.list();
        assert_eq!(list.len(), 1, "{list:?}");
        let audio = m.overs.audio(list[0].id).unwrap();
        // Past the second and a half the noise reduction remembers from
        // before the over.
        let pause = &audio[20_000..32_000];
        let power = pause.iter().map(|&v| (f64::from(v) / 32_767.0).powi(2));
        let level = 10.0 * (power.sum::<f64>() / pause.len() as f64).log10();
        assert!(level < -35.0, "{level:.1} dBFS");
    }
}
