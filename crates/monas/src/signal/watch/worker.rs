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

use super::{
    heard, next_channel, watch_centre_hz, BandSpec, BandWatch, FollowMode, Measure, Tracker,
    CARRIER_HZ, REPLY_HOLD_S,
};
use crate::hardware::{SampleGeometry, StreamBlock};
use crate::signal::listen::bands::{pieces, Band};
use crate::signal::listen::SquelchKind;
use crate::signal::stream::plan_block;
use crate::sked::Broadcast;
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
    /// The band's history, a row each level.
    history: BandHistory,
    /// The listened carrier's last minute, and the frequency it is of.
    minute: std::collections::VecDeque<(f64, f64)>,
    minute_of: Option<u64>,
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
    land: bool,
    position: Option<(f64, f64)>,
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
                land: m.watch.land,
                position: m.home.position(),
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
            self.history = BandHistory::default();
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
        let row_s = watch.level_every_s();
        let bin_hz = watch.bin_hz();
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
        let shortwave = (!pieces(asked.band).is_empty())
            .then(|| self.carriers(&asked, &levels, b.centre_hz, bin_hz, listened, at_s));
        let published = Arc::new(
            self.log
                .as_ref()
                .map_or_else(|| Tracker::new(channels.len()), |(_, t)| t.clone()),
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
        if let Some(ch) = next {
            // Only while the listener is where this was decided for.
            if m.listen.tuning.map(|t| t.hz) == asked.listened_hz {
                let _ = crate::engine::command::retune_within_span(&mut m, channels[ch].hz);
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
