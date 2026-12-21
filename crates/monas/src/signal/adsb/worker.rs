// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ADS-B worker: one thread, one block at a time, the pager worker's
//! shape and for its reasons. It owns the receiver and what it carries
//! between blocks, so the decoder under it stays a pure function tested with
//! no radio.
//!
//! **It decodes only what it can stand behind.** A frame is read only at
//! 1090 MHz exactly and at the one rate the receiver keeps up with live
//! ([`RATE_HZ`]); anything else is said ([`Readiness`]) and nothing is
//! decoded, rather than a receiver tuned beside the channel being shown as an
//! empty sky. The receiver also reads 10 MS/s offline, at about one and a
//! half times the time the samples took: live, it would lose a third of them.
//!
//! **A hole in the samples is not a hole in the clock.** A block the feed
//! refused, or one the driver says it dropped, still advances the stream's
//! pair count (`RxContext::stream_pairs`), so the block after it is placed
//! exactly: the receiver finishes the segment before the hole and shares no
//! sample across it, and the CPR halves on either side are still paired by
//! their true times. Only a new stream (the count starts again), a retune or
//! a new rate ends the receive epoch, and with it every waiting half
//! (`state::adsb`).
//!
//! **Time is the samples'.** A frame's place in its epoch is its first IQ
//! pair over the rate, not the moment the worker got round to it.
//!
//! **The radio's own DC is taken out first.** A pulse is read by its power,
//! and an offset under it is power that is always there: at a quarter of a
//! weak pulse's amplitude it costs most of the frames. It is measured in each
//! block from the quiet between the pulses ([`quiet_mean`]).
//!
//! One lock block a block, and every float outside it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::Receiver as Feed;
use num_complex::Complex;

use super::{FrameOutcome, Receiver, ReceiverStats, StreamEvent};
use crate::hardware::{AcquisitionKind, DeviceCapabilities, SampleGeometry, StreamBlock};
use crate::signal::stream::plan_block;
use crate::state::adsb::{Readiness, Stamp};
use crate::state::SdrMetrics;

/// The channel: 1090 MHz, received at the radio's centre.
pub const CENTRE_HZ: u64 = 1_090_000_000;

/// The rate the receiver is run at live: the Airspy R2's lower one, at which
/// it spends well under a core.
pub const RATE_HZ: f64 = 2_500_000.0;

/// How much one block moves the load reading, as the pager's.
const LOAD_ALPHA: f64 = 0.05;

/// How often silent aircraft are let go.
const EXPIRE_EVERY: Duration = Duration::from_secs(1);

/// Whether a block captured at this tuning can be decoded.
pub fn readiness(centre_hz: u64, rate_hz: f64) -> Readiness {
    if centre_hz != CENTRE_HZ {
        Readiness::WrongCentre { centre_hz }
    } else if (rate_hz - RATE_HZ).abs() >= 0.5 {
        Readiness::UnsupportedRate { rate_hz }
    } else {
        Readiness::Listening
    }
}

/// Whether the radio gives [`RATE_HZ`] exactly.
pub fn offers_rate(caps: &DeviceCapabilities) -> bool {
    if caps.sample_rates.is_empty() {
        (caps.sample_rate_min_hz..=caps.sample_rate_max_hz).contains(&RATE_HZ)
    } else {
        caps.sample_rates.iter().any(|&o| (o - RATE_HZ).abs() < 0.5)
    }
}

/// Whether this radio can run the ADS-B screen, and if not, the one sentence
/// that says why: on the menu beside the refused view.
pub fn verdict(caps: &DeviceCapabilities) -> Result<(), String> {
    if caps.acquisition != AcquisitionKind::IqSamples {
        return Err("this radio gives spectrum traces, and ADS-B is read from IQ samples".into());
    }
    if !caps.tunes(CENTRE_HZ) {
        return Err(format!(
            "this radio tunes {}, and ADS-B is at 1090 MHz",
            caps.bands_text()
        ));
    }
    if !offers_rate(caps) {
        return Err(format!(
            "this radio runs at {:.3} to {:.3} MS/s, and the ADS-B receiver runs at 2.5 MS/s",
            caps.sample_rate_min_hz / 1e6,
            caps.sample_rate_max_hz / 1e6
        ));
    }
    Ok(())
}

/// How many samples of a block the middle of the quiet is looked for in.
const QUIET_PROBES: usize = 2048;

/// The offset the samples stand on, from the quiet between the pulses: the
/// mean of those near the median. A plain mean would be pulled toward every
/// strong burst in the block, and a median alone would step by whole codes
/// of an 8-bit radio.
fn quiet_mean(iq: &[Complex<f32>]) -> Complex<f32> {
    let axis = |of: fn(&Complex<f32>) -> f32| {
        let stride = iq.len().div_ceil(QUIET_PROBES).max(1);
        let mut probes: Vec<f32> = iq.iter().step_by(stride).map(of).collect();
        probes.retain(|v| v.is_finite());
        if probes.is_empty() {
            return 0.0;
        }
        let mid = probes.len() / 2;
        let centre = *probes.select_nth_unstable_by(mid, f32::total_cmp).1;
        for v in &mut probes {
            *v = (*v - centre).abs();
        }
        // Three sigma of the quiet, as its median deviation gives it.
        let reach = 4.45 * *probes.select_nth_unstable_by(mid, f32::total_cmp).1;
        let (sum, n) = iq
            .iter()
            .map(of)
            .filter(|v| (v - centre).abs() <= reach)
            .fold((0.0f64, 0u32), |(s, n), v| (s + f64::from(v), n + 1));
        if n == 0 {
            centre
        } else {
            (sum / f64::from(n)) as f32
        }
    };
    Complex::new(axis(|z| z.re), axis(|z| z.im))
}

pub struct AdsbWorker {
    rx: Feed<StreamBlock>,
    state: Arc<Mutex<SdrMetrics>>,
    geometry: SampleGeometry,
}

impl AdsbWorker {
    pub fn new(
        rx: Feed<StreamBlock>,
        state: Arc<Mutex<SdrMetrics>>,
        geometry: SampleGeometry,
    ) -> Self {
        Self {
            rx,
            state,
            geometry,
        }
    }

    /// Until the feed's sender is gone; what the receiver still holds is
    /// published then.
    pub fn run(self) {
        let mut session = Session::new(self.geometry);
        while let Ok(block) = self.rx.recv() {
            session.block(&block, &self.state);
        }
        session.finish(&self.state);
    }
}

/// A receive epoch's clock: where it began, at what rate.
#[derive(Clone, Copy)]
struct Clock {
    first_pair: u64,
    rate_hz: f64,
}

/// What is carried from one block to the next.
struct Session {
    geometry: SampleGeometry,
    last_seq: u64,
    drop_ref: Option<u64>,
    next_pair: Option<u64>,
    tuning: Option<(u64, f64)>,
    receiver: Option<(Receiver, Clock)>,
    /// The funnel of the receivers already finished this session.
    done: ReceiverStats,
    iq: Vec<Complex<f32>>,
    power: Vec<f32>,
    load: Option<f64>,
    last_expire: Option<Instant>,
}

impl Session {
    fn new(geometry: SampleGeometry) -> Self {
        Self {
            geometry,
            last_seq: 0,
            drop_ref: None,
            next_pair: None,
            tuning: None,
            receiver: None,
            done: ReceiverStats::default(),
            iq: Vec::new(),
            power: Vec::new(),
            load: None,
            last_expire: None,
        }
    }

    /// Finish the receiver, if any: its last frames, in its own epoch.
    fn close(&mut self) -> Option<(Vec<StreamEvent>, Clock)> {
        let (mut receiver, clock) = self.receiver.take()?;
        let mut events = Vec::new();
        receiver.finish(|e| events.push(e));
        self.done = sum(self.done, receiver.stats());
        Some((events, clock))
    }

    fn block(&mut self, b: &StreamBlock, state: &Mutex<SdrMetrics>) {
        let started = self.drop_ref.is_some();
        let plan = plan_block(b.seq, b.gap_before, self.last_seq, self.drop_ref);
        self.last_seq = b.seq;
        self.drop_ref = Some(b.seq);
        let broke = started && !plan.contiguous;

        crate::signal::demod::decode(&b.bytes, self.geometry, usize::MAX, &mut self.iq);
        let pairs = self.iq.len() as u64;
        // The count starting again is a new stream; a count ahead of the
        // last block's end is a hole the receiver closes itself.
        let restarted = self.next_pair.is_some_and(|next| b.first_pair < next);
        self.next_pair = Some(b.first_pair + pairs);
        let tuning = (b.centre_hz, b.rate_hz);
        let retuned = self.tuning.is_some_and(|t| t != tuning);
        self.tuning = Some(tuning);
        let ready = readiness(b.centre_hz, b.rate_hz);

        // A new stream, a retune or a tuning that cannot be read ends the
        // epoch.
        let mut ended = if restarted || retuned || ready != Readiness::Listening {
            self.close()
        } else {
            None
        };
        let t0 = Instant::now();
        let mut events = Vec::new();
        let mut clock = None;
        if ready == Readiness::Listening && self.receiver.is_none() {
            if let Ok(r) = Receiver::new(b.rate_hz) {
                let c = Clock {
                    first_pair: b.first_pair,
                    rate_hz: b.rate_hz,
                };
                self.receiver = Some((r, c));
            }
        }
        if let Some((receiver, c)) = &mut self.receiver {
            self.power.clear();
            let dc = quiet_mean(&self.iq);
            self.power
                .extend(self.iq.iter().map(|z| (z - dc).norm_sqr()));
            match receiver.push_power(b.first_pair, &self.power, |e| events.push(e)) {
                Ok(()) => clock = Some(*c),
                Err(_) => events.clear(),
            }
        }
        if clock.is_none() && self.receiver.is_some() {
            // Samples the receiver cannot take (not finite): the epoch ends
            // here rather than reading across them.
            ended = ended.or(self.close());
        }
        let spent = t0.elapsed().as_secs_f64();
        if b.rate_hz > 0.0 && pairs > 0 {
            let share = spent / (pairs as f64 / b.rate_hz);
            self.load = Some(match self.load {
                Some(l) => l + LOAD_ALPHA * (share - l),
                None => share,
            });
        }
        let stats = sum(
            self.done,
            self.receiver
                .as_ref()
                .map_or(ReceiverStats::default(), |(r, _)| r.stats()),
        );
        let now = Instant::now();
        let expire = self
            .last_expire
            .is_none_or(|t| now.saturating_duration_since(t) >= EXPIRE_EVERY);
        if expire {
            self.last_expire = Some(now);
        }

        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        let a = &mut m.adsb;
        a.feed.blocks_in = a.feed.blocks_in.saturating_add(1);
        a.feed.gaps = a.feed.gaps.saturating_add(u64::from(broke));
        a.feed.blocks_lost = a.feed.blocks_lost.saturating_add(plan.dropped);
        a.feed.last_block = Some(now);
        if broke || plan.dropped > 0 {
            a.feed.last_loss = Some(now);
        }
        a.feed.load = self.load;
        a.readiness = ready;
        publish(&mut m, ended, clock, events, stats);
        if expire {
            m.adsb.expire(now);
        }
    }

    fn finish(&mut self, state: &Mutex<SdrMetrics>) {
        let ended = self.close();
        let mut m = state.lock().unwrap_or_else(|e| e.into_inner());
        publish(&mut m, ended, None, Vec::new(), self.done);
    }
}

/// Into the state, inside the caller's lock: the frames of an epoch that
/// ended and the start of a new one, then this block's frames.
fn publish(
    m: &mut SdrMetrics,
    ended: Option<(Vec<StreamEvent>, Clock)>,
    current: Option<Clock>,
    events: Vec<StreamEvent>,
    stats: ReceiverStats,
) {
    let home = m.home.position();
    let unix_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let at = Instant::now();
    let a = &mut m.adsb;
    a.stats = stats;
    let take = |a: &mut crate::state::AdsbState, events: &[StreamEvent], clock: Clock| {
        for e in events {
            if let FrameOutcome::Accepted(frame) = e.outcome {
                let seconds = e.first_pair.saturating_sub(clock.first_pair) as f64 / clock.rate_hz;
                let stamp = Stamp {
                    epoch: a.epoch,
                    pair: e.first_pair,
                    elapsed: Duration::from_secs_f64(seconds),
                    at,
                    unix_s,
                };
                a.heard(&frame, e.preamble.contrast as f32, stamp, home);
            }
        }
    };
    if let Some((events, clock)) = ended {
        take(a, &events, clock);
        a.break_epoch();
    }
    if let Some(clock) = current {
        take(a, &events, clock);
    }
}

fn sum(a: ReceiverStats, b: ReceiverStats) -> ReceiverStats {
    ReceiverStats {
        accepted: a.accepted + b.accepted,
        crc_rejected: a.crc_rejected + b.crc_rejected,
        unsupported_format: a.unsupported_format + b.unsupported_format,
        incomplete: a.incomplete + b.incomplete,
        ambiguous: a.ambiguous + b.ambiguous,
        discontinuities: a.discontinuities + b.discontinuities,
    }
}

/// Replays a recording through the worker the radio feeds, for renders and
/// checks on the air rather than on made-up traffic.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::signal::dsp::resample::Resampler;

    /// How many pairs one replayed block carries.
    const BLOCK_PAIRS: usize = 65_536;

    /// Unsigned 8-bit IQ recorded at 1090 MHz and `rate_hz` (a whole number
    /// of kHz), moved onto [`RATE_HZ`] and run through [`AdsbWorker`] into
    /// `state` as one unbroken stream. Returns the pairs the worker was given.
    pub fn replay_cu8(raw: &[u8], rate_hz: f64, state: &Arc<Mutex<SdrMetrics>>) -> usize {
        let iq: Vec<Complex<f32>> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[i, q]| Complex::new(i as f32 - 127.5, q as f32 - 127.5) / 127.5)
            .collect();
        let (up, down) = ((RATE_HZ / 1e3) as usize, (rate_hz / 1e3).round() as usize);
        let moved = if up == down {
            iq
        } else {
            let mut resampler = Resampler::new(up, down, 0.1, 70.0);
            // Silence after the end, so the filter gives back the recording's
            // last pairs too.
            let tail = 2 * resampler.delay_input_samples().ceil() as usize + 1;
            let mut iq = iq;
            iq.resize(iq.len() + tail, Complex::new(0.0, 0.0));
            let mut out = Vec::with_capacity(iq.len() * up / down + 1);
            resampler.process(&iq, &mut out);
            out
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        for (n, c) in moved.chunks(BLOCK_PAIRS).enumerate() {
            let bytes = c
                .iter()
                .flat_map(|z| {
                    let i = ((z.re * 16384.0).round() as i16).to_le_bytes();
                    let q = ((z.im * 16384.0).round() as i16).to_le_bytes();
                    [i[0], i[1], q[0], q[1]]
                })
                .collect();
            let block = StreamBlock {
                seq: n as u64,
                gap_before: false,
                bytes,
                first_pair: (n * BLOCK_PAIRS) as u64,
                centre_hz: CENTRE_HZ,
                rate_hz: RATE_HZ,
            };
            tx.send(block).expect("the receiving end is held below");
        }
        drop(tx);
        let geometry = SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 16384.0,
            converter_bits: Some(8),
        };
        AdsbWorker::new(rx, Arc::clone(state), geometry).run();
        moved.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::signal::adsb::testing::{iq_burst, IDENTIFICATION, POSITION_EVEN, POSITION_ODD};
    use monas_dsp::testkit::Rng;

    /// The Airspy R2's own bytes: 12-bit samples in signed 16-bit words.
    fn geometry() -> SampleGeometry {
        SampleGeometry {
            format: SampleFormat::Int16,
            full_scale: 16384.0,
            converter_bits: Some(12),
        }
    }

    fn bytes(iq: &[Complex<f32>]) -> Vec<u8> {
        iq.iter()
            .flat_map(|z| {
                let q = |v: f32| ((v * 16384.0).round() as i16).to_le_bytes();
                let (i, q2) = (q(z.re), q(z.im));
                [i[0], i[1], q2[0], q2[1]]
            })
            .collect()
    }

    /// Bursts of `frames`, `gap_us` apart, at `rate`.
    fn air(frames: &[[u8; 14]], rate: f64, gap_us: f64) -> Vec<Complex<f32>> {
        let per = (gap_us * rate / 1e6) as usize;
        frames
            .iter()
            .flat_map(|f| iq_burst(f, rate, 17.3, 0.4, per))
            .collect()
    }

    fn blocks(iq: &[Complex<f32>], pairs: usize, centre_hz: u64, rate: f64) -> Vec<StreamBlock> {
        iq.chunks(pairs)
            .scan(0u64, |at, c| {
                let b = StreamBlock {
                    seq: *at / pairs as u64,
                    gap_before: false,
                    bytes: bytes(c),
                    first_pair: *at,
                    centre_hz,
                    rate_hz: rate,
                };
                *at += c.len() as u64;
                Some(b)
            })
            .collect()
    }

    fn run(blocks: Vec<StreamBlock>) -> SdrMetrics {
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        let (tx, rx) = crossbeam_channel::unbounded();
        for b in blocks {
            tx.send(b).unwrap();
        }
        drop(tx);
        AdsbWorker::new(rx, Arc::clone(&state), geometry()).run();
        let m = state.lock().unwrap().clone();
        m
    }

    /// From the radio's 16-bit bytes in blocks that split the bursts: the
    /// aircraft named and placed, every frame once.
    #[test]
    fn frames_split_across_blocks_become_one_placed_aircraft() {
        {
            let rate = RATE_HZ;
            let iq = air(&[IDENTIFICATION, POSITION_ODD, POSITION_EVEN], rate, 400.0);
            let m = run(blocks(&iq, 777, CENTRE_HZ, rate));
            assert_eq!(m.adsb.readiness, Readiness::Listening);
            assert_eq!(m.adsb.received, 3, "{rate}");
            assert_eq!(m.adsb.stats.accepted, 3);
            assert_eq!(
                m.adsb.tracks[&0x48_40_D6].callsign.as_ref().unwrap().value,
                "KLM1023"
            );
            let placed = &m.adsb.tracks[&0x40_62_1D];
            assert!(placed.position.is_some(), "{rate}: {:?}", placed.unresolved);
            assert_eq!(m.adsb.feed.gaps, 0);
            assert!(m.adsb.feed.load.is_some());
        }
    }

    /// The offset is the quiet's: with a burst on the air a third of the time,
    /// all at one phase, it moves by less than half the noise.
    #[test]
    fn the_quiet_mean_is_not_pulled_by_the_pulses() {
        let dc = Complex::new(0.05, -0.02);
        let mut iq = air(&[IDENTIFICATION; 40], RATE_HZ, 400.0);
        let noise = Rng::new(7).noise(iq.len(), 2e-4);
        for (z, n) in iq.iter_mut().zip(noise) {
            *z += dc + n;
        }
        let mean = iq.iter().sum::<Complex<f32>>() / iq.len() as f32;
        assert!((mean - dc).norm() > 0.05, "a plain mean is: {mean}");
        let off = (quiet_mean(&iq) - dc).norm();
        assert!(off < 4e-3, "{off}");
        assert_eq!(quiet_mean(&[]), Complex::new(0.0, 0.0));
    }

    /// Weak bursts in noise on an offset as large as the noise: as many
    /// frames as without it.
    #[test]
    fn a_dc_offset_costs_no_frames() {
        let frames = [IDENTIFICATION; 60];
        let heard = |dc: Complex<f32>| {
            let mut iq = air(&frames, RATE_HZ, 400.0);
            // 0.4 pulses, 16 dB over the noise.
            let noise = Rng::new(3).noise(iq.len(), 0.16 / 40.0);
            for (z, n) in iq.iter_mut().zip(noise) {
                *z += dc + n;
            }
            run(blocks(&iq, 16_384, CENTRE_HZ, RATE_HZ)).adsb.received
        };
        let clean = heard(Complex::new(0.0, 0.0));
        let offset = heard(Complex::new(0.1, 0.05));
        assert!(clean >= 55, "{clean}");
        assert!(offset + 1 >= clean, "{offset} of {clean}");
    }

    /// A block the feed could not take between the two halves is a hole
    /// in the samples, not in the clock: the gap is counted, the epoch
    /// holds, and the halves are paired.
    #[test]
    fn a_skipped_block_between_the_halves_still_places_the_aircraft() {
        let iq = air(&[POSITION_ODD, POSITION_EVEN], RATE_HZ, 400.0);
        let mut bs = blocks(&iq, 1000, CENTRE_HZ, RATE_HZ);
        assert_eq!(bs.len(), 2);
        bs[1].seq += 1;
        bs[1].first_pair += 1000;
        let m = run(bs);
        assert_eq!(m.adsb.feed.gaps, 1);
        // One epoch ended: the one the run's end closed.
        assert_eq!(m.adsb.epoch, 1);
        assert!(m.adsb.tracks[&0x40_62_1D].position.is_some());
    }

    /// A stream started again counts from zero: a new epoch, and no
    /// position made from halves on either side of the pause.
    #[test]
    fn a_new_stream_between_the_halves_places_nothing() {
        let iq = air(&[POSITION_ODD, POSITION_EVEN], RATE_HZ, 400.0);
        let mut bs = blocks(&iq, 1000, CENTRE_HZ, RATE_HZ);
        bs[1].first_pair = 0;
        let m = run(bs);
        // The restart's, then the run's end.
        assert_eq!(m.adsb.epoch, 2);
        assert!(m.adsb.tracks[&0x40_62_1D].position.is_none());
    }

    /// Retuned away and back between the halves: a new epoch too.
    #[test]
    fn a_retune_between_the_halves_places_nothing() {
        let iq = air(&[POSITION_ODD, POSITION_ODD, POSITION_EVEN], RATE_HZ, 400.0);
        let mut bs = blocks(&iq, 1000, CENTRE_HZ, RATE_HZ);
        bs[1].centre_hz = CENTRE_HZ + 1_000_000;
        let m = run(bs);
        // The retune's, then the run's end.
        assert_eq!(m.adsb.epoch, 2);
        assert!(m.adsb.tracks[&0x40_62_1D].position.is_none());
    }

    /// Tuned beside 1090 MHz, or at a rate not qualified, nothing is decoded
    /// and the reason is published.
    #[test]
    fn a_wrong_tuning_decodes_nothing_and_says_why() {
        let rate = RATE_HZ;
        let iq = air(&[IDENTIFICATION], rate, 400.0);
        let m = run(blocks(&iq, 4096, CENTRE_HZ + 25_000, rate));
        assert_eq!(
            m.adsb.readiness,
            Readiness::WrongCentre {
                centre_hz: CENTRE_HZ + 25_000
            }
        );
        assert_eq!(m.adsb.received, 0);

        let m = run(blocks(&iq, 4096, CENTRE_HZ, 10_000_000.0));
        assert_eq!(
            m.adsb.readiness,
            Readiness::UnsupportedRate {
                rate_hz: 10_000_000.0
            }
        );
        assert_eq!(m.adsb.received, 0);
    }

    /// The R2 runs the screen at 2.5 MS/s, from its list; a HackRF too,
    /// from its continuous range; an HF+ never reaches 1090 MHz, and a tinySA's
    /// traces are no IQ. Each refusal says which.
    #[test]
    fn a_radio_is_admitted_by_its_reach_its_samples_and_its_rates() {
        let r2 = crate::hardware::native::airspy::caps();
        assert_eq!(verdict(&r2), Ok(()));
        assert!(offers_rate(&r2));
        let hackrf = crate::hardware::native::hackrf::caps();
        assert!(offers_rate(&hackrf));

        let hf = crate::hardware::native::airspyhf::observer_caps();
        assert!(verdict(&hf).unwrap_err().contains("1090 MHz"));

        let traces = DeviceCapabilities {
            acquisition: AcquisitionKind::PowerTrace,
            ..r2.clone()
        };
        assert!(verdict(&traces).unwrap_err().contains("IQ samples"));

        let slow = DeviceCapabilities {
            sample_rates: vec![3_000_000.0, 6_000_000.0],
            ..r2
        };
        assert!(!offers_rate(&slow));
        assert!(verdict(&slow).unwrap_err().contains("2.5 MS/s"));
    }

    /// The tuning check itself: 10 MS/s is read offline, not live.
    #[test]
    fn only_1090_mhz_at_2_5_ms_is_listened_to() {
        assert_eq!(readiness(CENTRE_HZ, 2_500_000.0), Readiness::Listening);
        assert!(matches!(
            readiness(CENTRE_HZ, 10_000_000.0),
            Readiness::UnsupportedRate { .. }
        ));
        assert!(matches!(
            readiness(1_089_999_999, 2_500_000.0),
            Readiness::WrongCentre { .. }
        ));
        assert!(matches!(
            readiness(CENTRE_HZ, 6_000_000.0),
            Readiness::UnsupportedRate { .. }
        ));
    }

    /// An RTL-style recording at 2 MS/s, unsigned 8-bit, replayed through
    /// the worker on its own grid to the recording's last pair. A clean
    /// pulse squared off at 2 MS/s is not band-limited, so the resampler's
    /// filter rings on its edges and a frame may be lost here that a real
    /// recording keeps; the halves are still paired across it.
    #[test]
    fn a_2_ms_recording_replays_through_the_worker() {
        let iq = air(
            &[IDENTIFICATION, POSITION_ODD, POSITION_EVEN],
            2_000_000.0,
            400.0,
        );
        let raw: Vec<u8> = iq
            .iter()
            .flat_map(|z| {
                let q = |v: f32| (v * 127.5 + 127.5).round().clamp(0.0, 255.0) as u8;
                [q(z.re), q(z.im)]
            })
            .collect();
        let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
        let pairs = testing::replay_cu8(&raw, 2_000_000.0, &state);
        assert!(pairs >= iq.len() * 5 / 4, "{pairs}");
        let m = state.lock().unwrap().clone();
        assert_eq!(m.adsb.readiness, Readiness::Listening);
        assert_eq!(m.adsb.feed.gaps, 0);
        let placed = &m.adsb.tracks[&0x40_62_1D];
        assert!(placed.position.is_some(), "{:?}", placed.unresolved);
    }
}
