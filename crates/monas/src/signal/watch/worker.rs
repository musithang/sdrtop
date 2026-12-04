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

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use crossbeam_channel::Receiver;
use num_complex::Complex;

use super::{
    next_channel, watch_centre_hz, BandSpec, BandWatch, FollowMode, Tracker, REPLY_HOLD_S,
};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::listen::bands::Band;
use crate::signal::listen::SquelchKind;
use crate::signal::stream::plan_block;
use crate::state::watch::{HISTORY_ROW_S, HISTORY_S, LIT_AT_DB};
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

/// The band's place in a stream: its spec, the radio's centre and rate.
type Built = (&'static str, u64, u64);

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
    /// The band's history, and the row being gathered with when it began.
    history: Arc<VecDeque<Vec<f32>>>,
    row: Option<(f64, Vec<f32>)>,
}

/// What a level is decided against, read in one lock block.
/// One watch: its band, and when it began. The same band watched again
/// after a pause is another watch, with a log of its own.
type Watched = (&'static str, Option<std::time::SystemTime>);

struct Asked {
    band: &'static Band,
    since: Option<std::time::SystemTime>,
    follow: FollowMode,
    skipped: BTreeSet<usize>,
    open_db: f64,
    lit_at_default: bool,
    listened_hz: Option<u64>,
    tone_hz: Option<f32>,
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
            history: Arc::default(),
            row: None,
        }
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>) {
        let asked = {
            let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(band) = m.watch.band else {
                drop(m);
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
                since: m.watch.since,
                follow: m.watch.follow,
                skipped: m.watch.skipped.clone(),
                open_db,
                lit_at_default,
                listened_hz: m.listen.tuning.map(|t| t.hz),
                tone_hz: m.listen.heard.as_ref().and_then(|h| h.tone_hz),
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

        let watched = (asked.band.id, asked.since);
        if self.log.as_ref().map(|(w, _)| *w) != Some(watched) {
            self.log = Some((watched, Tracker::new(asked.band.channels().len())));
            self.band = None;
            self.clock_s = 0.0;
            self.history = Arc::default();
            self.row = None;
        }
        let key = (asked.band.id, b.centre_hz, b.rate_hz.to_bits());
        if self.band.as_ref().map(|(k, _)| *k) != Some(key) {
            let Some(spec) = spec_of(asked.band) else {
                return;
            };
            self.band = Some((key, BandWatch::new(spec, b.centre_hz as f64, b.rate_hz)));
            self.broken = self.broken || started;
        } else if started && (!plan.contiguous || lost > 0) {
            if let Some((_, w)) = &mut self.band {
                w.reset();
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
        let Some(levels) = watch.push(&self.iq) else {
            return;
        };
        let Some((_, tracker)) = &mut self.log else {
            return;
        };
        let gap = std::mem::take(&mut self.broken);
        tracker.push(&levels, at_s, gap, asked.open_db);
        let channels = asked.band.channels();
        let listened = asked
            .listened_hz
            .and_then(|hz| channels.iter().position(|c| c.hz.abs_diff(hz) <= 2));
        tracker.note_listened(listened, asked.tone_hz);
        let next = next_channel(tracker, listened, asked.follow, &asked.skipped, at_s);
        let open_now = listened.is_some_and(|l| tracker.open().iter().any(|o| o.0 == l));
        let hold_left_s = listened
            .filter(|_| !open_now)
            .and_then(|l| tracker.last_end_s(l))
            .map(|end| REPLY_HOLD_S - (at_s - end))
            .filter(|left| *left > 0.0);
        let published = Arc::new(tracker.clone());
        self.gather(&levels.spectrum_dbfs, at_s);
        let history = Arc::clone(&self.history);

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
        if let Some(ch) = next {
            // Only while the listener is where this was decided for.
            if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                let _ = crate::engine::command::retune_within_span(&mut m, channels[ch].hz);
            }
        }
    }
}

impl Session {
    /// Fold a spectrum into the row being gathered, and close the row once
    /// it covers [`HISTORY_ROW_S`]. A row of another width (the radio's rate
    /// changed) starts the history again.
    fn gather(&mut self, spectrum: &[f32], at_s: f64) {
        match &mut self.row {
            Some((_, row)) if row.len() == spectrum.len() => {
                for (r, &s) in row.iter_mut().zip(spectrum) {
                    *r = r.max(s);
                }
            }
            _ => {
                self.row = Some((at_s, spectrum.to_vec()));
                if self
                    .history
                    .front()
                    .is_some_and(|r| r.len() != spectrum.len())
                {
                    self.history = Arc::default();
                }
            }
        }
        let Some((began, _)) = &self.row else {
            return;
        };
        if at_s - began < HISTORY_ROW_S - 1e-6 {
            return;
        }
        let Some((_, row)) = self.row.take() else {
            return;
        };
        // A copy only while the state still holds the last one.
        let history = Arc::make_mut(&mut self.history);
        history.push_back(row);
        while history.len() as f64 > HISTORY_S / HISTORY_ROW_S {
            history.pop_front();
        }
    }
}

/// The band as the band watch takes it.
fn spec_of(band: &'static Band) -> Option<BandSpec> {
    let (lo_hz, hi_hz) = band.edges()?;
    Some(BandSpec {
        lo_hz,
        hi_hz,
        channels_hz: band.channels().iter().map(|c| c.hz as f64).collect(),
        channel_width_hz: band.bandwidth_hz,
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

    #[test]
    fn the_band_keeps_its_last_minute_a_row_each_half_second() {
        let iq = air(CENTRE, 446_031_250.0, 0.0, 0.0, 2.0);
        let m = run(watching(CENTRE), &blocks(&iq, CENTRE));
        let history = m.watch.history.expect("history");
        assert!((3..=4).contains(&history.len()), "{}", history.len());
        let (_, levels) = m.watch.levels.unwrap();
        assert!(history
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
}
