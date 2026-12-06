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

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use crossbeam_channel::Receiver;
use num_complex::Complex;

use super::LaneCutter;
use super::{
    heard, next_channel, watch_centre_hz, BandSpec, BandWatch, FollowMode, Measure, Tracker,
    CARRIER_HZ, LANE_AUDIO_HZ, REPLY_HOLD_S,
};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::listen::bands::{pieces, Band};
use crate::signal::listen::SquelchKind;
use crate::signal::stream::plan_block;
use crate::sked::airports::{self, Desk};
use crate::sked::Broadcast;
use crate::state::overs::OverStore;
use crate::state::watch::{
    keep_minute, BandHistory, Carrier, Visit, CARRIER_HEARD_DB, HISTORY_S, LIT_AT_DB,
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
    /// The last break in the stream, seconds of it: an over the log carries
    /// across it is kept again from there.
    break_s: f64,
}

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
    tone_hz: Option<f32>,
    land: bool,
    position: Option<(f64, f64)>,
    overs: Arc<OverStore>,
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
            break_s: 0.0,
        }
    }

    /// The desk's lanes go: every over being kept ends here, marked.
    fn end_lanes(&mut self, overs: &OverStore) {
        if let Some(mut lanes) = self.lanes.take() {
            lanes.break_off(self.log.as_ref().map(|(_, t)| t), overs);
            self.break_s = self.clock_s;
        }
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>) {
        let asked = {
            let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(band) = m.watch.band else {
                let overs = m.overs.clone();
                drop(m);
                self.end_lanes(&overs);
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
                tone_hz: m.listen.heard.as_ref().and_then(|h| h.tone_hz),
                land: m.watch.land,
                position: m.home.position(),
                overs: m.overs.clone(),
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
        let hz_of: Vec<Option<u64>> = match &asked.desk {
            Some(d) => d.freqs.iter().map(|f| f.hz).collect(),
            None => asked.band.channels().iter().map(|c| Some(c.hz)).collect(),
        };
        let watched = (asked.band.id, asked.since, hz_of.len());
        if self.log.as_ref().map(|(w, _)| *w) != Some(watched) {
            self.end_lanes(&asked.overs);
            self.log = Some((watched, Tracker::new(hz_of.len())));
            self.band = None;
            self.clock_s = 0.0;
            self.history = BandHistory::default();
        }
        let key = (asked.band.id, b.centre_hz, b.rate_hz.to_bits(), hz_of.len());
        if self.band.as_ref().map(|(k, _)| *k) != Some(key) {
            let spec = match &asked.desk {
                Some(d) => spec_of_desk(d, b.centre_hz as f64, b.rate_hz),
                None => spec_of(asked.band),
            };
            let Some(spec) = spec else {
                return;
            };
            self.end_lanes(&asked.overs);
            let width_hz = spec.channel_width_hz;
            let watch = BandWatch::new(spec, b.centre_hz as f64, b.rate_hz);
            self.lanes = asked.desk.as_ref().map(|_| Lanes::new(&watch, width_hz));
            self.band = Some((key, watch));
            self.broken = self.broken || started;
        } else if started && (!plan.contiguous || lost > 0) {
            if let Some((_, w)) = &mut self.band {
                w.reset();
            }
            if let Some(lanes) = &mut self.lanes {
                lanes.break_off(self.log.as_ref().map(|(_, t)| t), &asked.overs);
                self.break_s = self.clock_s;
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
            lanes.push(watch.band_iq(), &asked.overs);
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
        tracker.push(&levels, at_s, gap, asked.open_db);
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
        let next = next_channel(tracker, listened, asked.follow, &never, &weights, at_s);
        let open_now = listened.is_some_and(|l| tracker.open().iter().any(|o| o.0 == l));
        let hold_left_s = listened
            .filter(|_| !open_now)
            .and_then(|l| tracker.last_end_s(l))
            .map(|end| REPLY_HOLD_S - (at_s - end))
            .filter(|left| *left > 0.0);
        let shortwave = (!pieces(asked.band).is_empty())
            .then(|| self.carriers(&asked, &levels, b.centre_hz, bin_hz, listened, at_s));
        let published = Arc::new(
            self.log
                .as_ref()
                .map_or_else(|| Tracker::new(hz_of.len()), |(_, t)| t.clone()),
        );
        self.keep(&levels.spectrum_dbfs, row_s);
        let history = self.history.clone();

        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        // The watch may have gone, or begun again, while the level was
        // worked out.
        if m.watch.band.map(|b| b.id) != Some(asked.band.id) || m.watch.since != asked.since {
            return;
        }
        m.watch.levels = Some((Instant::now(), levels));
        m.watch.tracker = Some(published);
        m.watch.history = Some(history);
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

    /// Keep a level's spectrum as the history's newest row, `row_s` of the
    /// stream long. Rows of another width or length (the radio's rate
    /// changed) start the history again.
    fn keep(&mut self, spectrum: &[f32], row_s: f64) {
        let h = &mut self.history;
        if h.row_s != row_s || h.rows.front().is_some_and(|r| r.len() != spectrum.len()) {
            *h = BandHistory {
                row_s,
                rows: Arc::default(),
            };
        }
        // A copy only while the state still holds the last one.
        let rows = Arc::make_mut(&mut h.rows);
        rows.push_back(spectrum.to_vec());
        while rows.len() as f64 * row_s > HISTORY_S {
            rows.pop_front();
        }
    }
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
}
