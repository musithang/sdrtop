// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The ADS-B worker: one thread, one block at a time, the pager worker's
//! shape and for its reasons. It owns the receiver and what it carries
//! between blocks, so the decoder under it stays a pure function tested with
//! no radio.
//!
//! **It decodes only what it can stand behind.** A frame is read only at
//! 1090 MHz exactly and at a sample rate the receiver was qualified at
//! ([`PROFILES_HZ`]); anything else is said ([`Readiness`]) and nothing is
//! decoded, rather than a receiver tuned beside the channel being shown as an
//! empty sky.
//!
//! **Nothing is carried across a break.** A block that does not continue the
//! last (a refused block, a driver's drop, a new stream) or that came at
//! another tuning ends the receive epoch: the receiver finishes what it held,
//! its frames are published in the epoch they belong to, and a new epoch
//! begins, so no CPR half is ever paired with one from the other side of a
//! hole (`state::adsb`).
//!
//! **Time is the samples'.** A frame's place in its epoch is its first IQ
//! pair over the rate, not the moment the worker got round to it.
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

/// The sample rates the receiver is qualified at: the Airspy R2's two.
pub const PROFILES_HZ: [f64; 2] = [2_500_000.0, 10_000_000.0];

/// How much one block moves the load reading, as the pager's.
const LOAD_ALPHA: f64 = 0.05;

/// How often silent aircraft are let go.
const EXPIRE_EVERY: Duration = Duration::from_secs(1);

/// Whether a block captured at this tuning can be decoded.
pub fn readiness(centre_hz: u64, rate_hz: f64) -> Readiness {
    if centre_hz != CENTRE_HZ {
        Readiness::WrongCentre { centre_hz }
    } else if !PROFILES_HZ.contains(&rate_hz) {
        Readiness::UnsupportedRate { rate_hz }
    } else {
        Readiness::Listening
    }
}

/// The rate the ADS-B screen sets: the first qualified rate the radio
/// gives exactly, 2.5 MS/s where it can, so the receiver spends a quarter
/// of what 10 MS/s would cost.
pub fn rate_for(caps: &DeviceCapabilities) -> Option<f64> {
    PROFILES_HZ.into_iter().find(|&r| {
        if caps.sample_rates.is_empty() {
            (caps.sample_rate_min_hz..=caps.sample_rate_max_hz).contains(&r)
        } else {
            caps.sample_rates.iter().any(|&o| (o - r).abs() < 0.5)
        }
    })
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
    if rate_for(caps).is_none() {
        return Err(format!(
            "this radio runs at {:.3} to {:.3} MS/s, and the ADS-B receiver is qualified at 2.5 or 10 MS/s",
            caps.sample_rate_min_hz / 1e6,
            caps.sample_rate_max_hz / 1e6
        ));
    }
    Ok(())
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
        let continuous = self.next_pair == Some(b.first_pair);
        self.next_pair = Some(b.first_pair + pairs);
        let tuning = (b.centre_hz, b.rate_hz);
        let retuned = self.tuning.is_some_and(|t| t != tuning);
        self.tuning = Some(tuning);
        let ready = readiness(b.centre_hz, b.rate_hz);

        // A break, a retune or a tuning that cannot be read ends the epoch.
        let mut ended = if !continuous || retuned || ready != Readiness::Listening {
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
            self.power.extend(self.iq.iter().map(|z| z.norm_sqr()));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::SampleFormat;
    use crate::signal::adsb::testing::{iq_burst, IDENTIFICATION, POSITION_EVEN, POSITION_ODD};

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

    /// From the radio's 16-bit bytes in blocks that split the bursts, at
    /// both qualified rates: the aircraft named and placed, every frame once.
    #[test]
    fn frames_split_across_blocks_become_one_placed_aircraft() {
        for rate in PROFILES_HZ {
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

    /// A block lost between the two halves starts a new epoch: no position
    /// is made across the hole, and the gap is counted.
    #[test]
    fn a_lost_block_between_the_halves_places_nothing() {
        let rate = PROFILES_HZ[0];
        let iq = air(&[POSITION_ODD, POSITION_EVEN], rate, 400.0);
        // One burst a block, 400 µs each; the second block arrives after
        // a lost one.
        let mut bs = blocks(&iq, 1000, CENTRE_HZ, rate);
        assert_eq!(bs.len(), 2);
        bs[1].seq += 1;
        bs[1].first_pair += 1000;
        let m = run(bs);
        assert_eq!(m.adsb.feed.gaps, 1);
        assert!(m.adsb.epoch >= 1);
        let t = &m.adsb.tracks[&0x40_62_1D];
        assert!(t.position.is_none());
    }

    /// Tuned beside 1090 MHz, or at a rate not qualified, nothing is decoded
    /// and the reason is published.
    #[test]
    fn a_wrong_tuning_decodes_nothing_and_says_why() {
        let rate = PROFILES_HZ[0];
        let iq = air(&[IDENTIFICATION], rate, 400.0);
        let m = run(blocks(&iq, 4096, CENTRE_HZ + 25_000, rate));
        assert_eq!(
            m.adsb.readiness,
            Readiness::WrongCentre {
                centre_hz: CENTRE_HZ + 25_000
            }
        );
        assert_eq!(m.adsb.received, 0);

        let m = run(blocks(&iq, 4096, CENTRE_HZ, 2_400_000.0));
        assert_eq!(
            m.adsb.readiness,
            Readiness::UnsupportedRate {
                rate_hz: 2_400_000.0
            }
        );
        assert_eq!(m.adsb.received, 0);
    }

    /// The R2 runs the screen at 2.5 MS/s; a HackRF at 2.5 too, from its
    /// continuous range; an HF+ never reaches 1090 MHz, and a tinySA's
    /// traces are no IQ. Each refusal says which.
    #[test]
    fn a_radio_is_admitted_by_its_reach_its_samples_and_its_rates() {
        let r2 = crate::hardware::native::airspy::caps();
        assert_eq!(verdict(&r2), Ok(()));
        assert_eq!(rate_for(&r2), Some(2_500_000.0));
        let hackrf = crate::hardware::native::hackrf::caps();
        assert_eq!(rate_for(&hackrf), Some(2_500_000.0));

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
        assert_eq!(rate_for(&slow), None);
        assert!(verdict(&slow).unwrap_err().contains("2.5 or 10 MS/s"));
    }

    /// The tuning check itself.
    #[test]
    fn only_1090_mhz_at_a_qualified_rate_is_listened_to() {
        assert_eq!(readiness(CENTRE_HZ, 10_000_000.0), Readiness::Listening);
        assert_eq!(readiness(CENTRE_HZ, 2_500_000.0), Readiness::Listening);
        assert!(matches!(
            readiness(1_089_999_999, 2_500_000.0),
            Readiness::WrongCentre { .. }
        ));
        assert!(matches!(
            readiness(CENTRE_HZ, 6_000_000.0),
            Readiness::UnsupportedRate { .. }
        ));
    }
}
