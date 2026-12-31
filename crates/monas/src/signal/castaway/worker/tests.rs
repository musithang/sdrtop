// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use std::time::Duration;

use monas_dsp::testkit::Rng;
use monas_iridium::testing::{add, frame, Sits, CALL_A};
use monas_iridium::SAMPLES_PER_SYMBOL;

use super::super::testing::{Fleet, Listener};
use super::*;
use crate::geo::ellipsoid::Watcher;
use crate::hardware::SampleFormat;

fn geometry() -> SampleGeometry {
    SampleGeometry {
        format: SampleFormat::Int16,
        full_scale: 16384.0,
        converter_bits: Some(12),
    }
}

fn bytes(iq: &[Complex<f32>]) -> Vec<u8> {
    let q = |v: f32| ((v * 16384.0).round() as i16).to_le_bytes();
    iq.iter()
        .flat_map(|z| [q(z.re), q(z.im)].concat())
        .collect()
}

/// Symbols of plain tone before the word.
const TONE: usize = 64;
/// Where the first symbol of the made-up call sits, seconds.
const AT_S: f64 = 0.05;

/// A fifth of a second at `rate`, tuned to `centre_hz`, with one call in it
/// `offset_hz` over the ring channel, and noise.
fn air(rate: f64, centre_hz: u64, offset_hz: f64) -> Vec<Complex<f32>> {
    let slow = monas_iridium::RATE_HZ;
    let mut x = vec![Complex::default(); (0.2 * slow) as usize];
    let sits = Sits {
        at: AT_S * slow,
        offset_hz,
        drift_hz_s: 0.0,
        phase: 0.2,
        energy: 0.1,
    };
    add(&mut x, &frame(&CALL_A, 200, 1), sits);
    let (down, up) = ratio(rate);
    let mut r = Resampler::new(up, down, 0.3, 70.0);
    // Its delay made good in front, so the call sits where it was put.
    let late = r.delay_input_samples();
    let lead = late.ceil() as usize;
    let mut led = vec![Complex::default(); lead];
    led.extend(x);
    let mut wide = Vec::new();
    r.process(&led, &mut wide);
    let skip = ((lead as f64 - late) * rate / slow).round() as usize;
    let wide = &wide[skip..];
    let mut out = Vec::new();
    Nco::new(RING_CHANNEL_HZ - centre_hz as f64, rate).mix_into(wide, &mut out);
    let mut rng = Rng::new(5);
    for z in &mut out {
        let (a, b) = rng.normal_pair();
        *z += Complex::new(a as f32, b as f32) * 0.01;
    }
    out
}

/// A session, its state, and the end the solver would take jobs from.
struct Bench {
    session: Session,
    state: Mutex<SdrMetrics>,
    jobs: Feed<Job>,
    origin: Instant,
    seq: u64,
    pair: u64,
    steady: f64,
    asleep: f64,
}

impl Bench {
    fn new() -> Self {
        let (tx, jobs) = crossbeam_channel::bounded(1);
        Self {
            session: Session::new(geometry(), tx),
            state: Mutex::new(SdrMetrics::fixture()),
            jobs,
            origin: Instant::now(),
            seq: 0,
            pair: 0,
            steady: 100.0,
            asleep: 0.0,
        }
    }

    fn push(&mut self, iq: &[Complex<f32>], centre_hz: u64, rate_hz: f64) {
        for c in iq.chunks(65_536) {
            self.steady += c.len() as f64 / rate_hz;
            let block = StreamBlock {
                seq: self.seq,
                gap_before: false,
                bytes: bytes(c),
                first_pair: self.pair,
                centre_hz,
                rate_hz,
            };
            self.seq += 1;
            self.pair += c.len() as u64;
            let now = Arrival {
                origin: self.origin,
                steady: self.steady,
                wall: 1.7e9 + self.steady + self.asleep,
            };
            self.session.block(&block, now, &self.state);
        }
    }

    fn state(&self) -> crate::state::CastawayState {
        self.state.lock().unwrap().castaway.clone()
    }
}

#[test]
fn a_call_in_a_wide_band_is_read_at_its_own_frequency_and_time() {
    for rate in [1.0e6, 2.4e6, 2.5e6, 10.0e6, 20.0e6] {
        for offset in [-31_000.0, 12_345.0] {
            let mut b = Bench::new();
            b.push(&air(rate, CENTRE_HZ, offset), CENTRE_HZ, rate);
            b.push(
                &vec![Complex::default(); (rate / 10.0) as usize],
                CENTRE_HZ,
                rate,
            );
            let calls = &b.session.calls;
            assert_eq!(calls.len(), 1, "{rate} {offset}");
            let c = calls[0];
            assert_eq!((c.satellite, c.beam), (CALL_A.satellite, CALL_A.beam));
            assert!(
                (c.offset_hz - offset).abs() < 30.0,
                "{rate} {}",
                c.offset_hz
            );
            let word = AT_S + (TONE * SAMPLES_PER_SYMBOL) as f64 / monas_iridium::RATE_HZ;
            assert!(
                (c.t - 100.0 - word).abs() < 1e-4,
                "{rate} {}",
                c.t - 100.0 - word
            );
        }
    }
}

#[test]
fn a_rate_no_small_ratio_reaches_is_met_within_a_millionth() {
    assert_eq!(ratio(2.4e6), (5, 48));
    assert_eq!(ratio(10.0e6), (1, 40));
    for rate in [1.024e6, 2.048e6, 3.2e6, 61.44e6, 2_083_333.0] {
        let (up, down) = ratio(rate);
        let got = rate * up as f64 / down as f64;
        assert!((got / 250e3 - 1.0).abs() < 1e-6, "{rate}: {got}");
    }
}

/// A carrier a thousand times as strong as the call, where the first filter
/// folds it onto the channel, and one where the second does.
#[test]
fn a_strong_neighbour_does_not_fold_onto_the_channel() {
    let rate = 10.0e6;
    let quiet = air(rate, CENTRE_HZ, 5_000.0);
    for beside in [1.0e6 + 9_000.0, 250e3 + 9_000.0] {
        let mut iq = quiet.clone();
        let mut tone = Nco::new(RING_CHANNEL_HZ - CENTRE_HZ as f64 + beside, rate);
        let mut t = vec![Complex::default(); iq.len()];
        tone.fill(&mut t);
        for (z, t) in iq.iter_mut().zip(t) {
            *z = *z * 0.02 + t * 0.063;
        }
        let mut b = Bench::new();
        b.push(&iq, CENTRE_HZ, rate);
        b.push(&vec![Complex::default(); 1_000_000], CENTRE_HZ, rate);
        assert_eq!(b.session.calls.len(), 1, "{beside}");
    }
}

/// A hole in the middle: the calls either side keep their own times, and the
/// listening is two stretches.
#[test]
fn a_hole_moves_the_clock_and_joins_nothing() {
    let rate = 2.5e6;
    let iq = air(rate, CENTRE_HZ, 5_000.0);
    let mut b = Bench::new();
    b.push(&iq, CENTRE_HZ, rate);
    let lost = 3.0;
    b.pair += (lost * rate) as u64;
    b.seq += 40;
    b.steady += lost;
    b.push(&iq, CENTRE_HZ, rate);
    b.push(&vec![Complex::default(); 250_000], CENTRE_HZ, rate);
    let t: Vec<f64> = b.session.calls.iter().map(|c| c.t).collect();
    assert_eq!(t.len(), 2);
    let apart = iq.len() as f64 / rate + lost;
    assert!((t[1] - t[0] - apart).abs() < 1e-3, "{t:?}");
    assert_eq!(b.session.spans.len(), 2);
    let c = b.state();
    assert_eq!((c.feed.gaps, c.calls), (1, 2));
    assert!((c.listened_s - (2.0 * apart - 2.0 * lost + 0.1)).abs() < 0.01);
}

#[test]
fn a_break_ends_a_span_and_keeps_the_night() {
    let rate = 2.5e6;
    let iq = air(rate, CENTRE_HZ, 5_000.0);
    let mut b = Bench::new();
    b.push(&iq, CENTRE_HZ, rate);
    // Somewhere else for an hour, the counting begun anew.
    b.steady += 3600.0;
    b.pair = 0;
    b.push(&iq, CENTRE_HZ, rate);
    b.push(&vec![Complex::default(); 250_000], CENTRE_HZ, rate);
    let c = b.state();
    assert_eq!((c.calls, b.session.spans.len()), (2, 2));
    assert!(!c.jumped);
    let t: Vec<f64> = b.session.calls.iter().map(|c| c.t).collect();
    assert!((t[1] - t[0] - 3600.0 - 0.2).abs() < 0.01, "{t:?}");
}

#[test]
fn beside_the_channel_nothing_is_decoded_and_it_says_so() {
    let mut b = Bench::new();
    b.push(&vec![Complex::default(); 100_000], 1_090_000_000, 2.5e6);
    let c = b.state();
    assert_eq!(
        c.readiness,
        Readiness::Beside {
            centre_hz: 1_090_000_000,
            rate_hz: 2.5e6
        }
    );
    assert_eq!((c.listened_s, c.feed.blocks_in), (0.0, 2));
    b.push(&vec![Complex::default(); 100], CENTRE_HZ, 5e5);
    assert_eq!(b.state().readiness, Readiness::TooSlow { rate_hz: 5e5 });
    assert!(matches!(
        readiness(CENTRE_HZ, f64::NAN),
        Readiness::TooSlow { .. }
    ));
    assert_eq!(readiness(CENTRE_HZ, RATE_MIN_HZ), Readiness::Listening);
}

#[test]
fn a_night_the_computer_slept_through_is_not_joined() {
    let rate = 2.5e6;
    let iq = air(rate, CENTRE_HZ, 5_000.0);
    let mut b = Bench::new();
    b.push(&iq, CENTRE_HZ, rate);
    b.push(&vec![Complex::default(); 250_000], CENTRE_HZ, rate);
    assert_eq!(b.state().calls, 1);
    b.asleep = 1800.0;
    b.push(&iq, CENTRE_HZ, rate);
    b.push(&vec![Complex::default(); 250_000], CENTRE_HZ, rate);
    let c = b.state();
    assert!(c.jumped);
    assert_eq!((c.calls, c.night, b.session.spans.len()), (1, 1, 1));
}

#[test]
fn a_forgotten_night_does_not_come_back() {
    let rate = 2.5e6;
    let mut b = Bench::new();
    b.push(&air(rate, CENTRE_HZ, 5_000.0), CENTRE_HZ, rate);
    let old = Job {
        night: 0,
        t: 100.0,
        calls: b.session.calls.clone(),
        spans: b.session.spans.clone(),
    };
    b.state.lock().unwrap().castaway.forget();
    old.work(&b.state);
    b.push(&vec![Complex::default(); 250_000], CENTRE_HZ, rate);
    let c = b.state();
    assert_eq!((c.calls, c.night), (0, 1));
    assert!(c.answer.is_none() && c.last_heard.is_empty());
}

#[test]
fn calls_older_than_two_days_are_let_go() {
    let mut b = Bench::new();
    let fleet = Fleet::new(3);
    let l = Listener {
        fleet: &fleet,
        place: (47.497, 19.04),
        crystal: |_| 1.0,
        open: |_, _| 0.1,
        seed: 1,
    };
    b.session.calls = l.calls(0.0, 3600.0);
    b.session.spans = vec![Span {
        from: 0.0,
        to: 3600.0,
    }];
    let all = b.session.calls.len();
    b.session.let_go(KEEP_S + 300.0);
    assert_eq!(b.session.calls.len(), all);
    b.session.let_go(KEEP_S + 1800.0);
    assert!(b.session.calls.iter().all(|c| c.t >= 1800.0));
    assert!(b.session.calls.len() < all && !b.session.calls.is_empty());
    assert_eq!(b.session.spans[0].from, 1800.0);
    b.session.let_go(KEEP_S + 4000.0);
    assert!(b.session.calls.is_empty() && b.session.spans.is_empty());
}

/// The solver never answers here: blocks go on being taken, nothing more is
/// asked of it, and once it has answered it is left to rest.
#[test]
fn a_slow_solve_does_not_hold_up_the_samples() {
    let rate = 2.5e6;
    let iq = air(rate, CENTRE_HZ, 5_000.0);
    let quiet = vec![Complex::default(); 250_000];
    let mut b = Bench::new();
    b.steady += REST_S;
    for _ in 0..3 {
        b.push(&iq, CENTRE_HZ, rate);
        b.push(&quiet, CENTRE_HZ, rate);
        b.steady += REST_S;
        b.pair += (REST_S * rate) as u64;
    }
    b.push(&quiet, CENTRE_HZ, rate);
    assert_eq!(b.state().calls, 3);
    assert!(b.state().solving);
    let job = b.jobs.try_recv().unwrap();
    assert!(b.jobs.try_recv().is_err());
    assert!(job.calls.len() < 3);
    job.work(&b.state);
    assert!(!b.state().solving && b.state().answer.is_some());
    // Seen answered now; asked again only after the rest.
    b.push(&quiet, CENTRE_HZ, rate);
    assert!(b.jobs.try_recv().is_err());
    b.steady += REST_S;
    b.pair += (REST_S * rate) as u64;
    b.push(&quiet, CENTRE_HZ, rate);
    assert_eq!(b.jobs.try_recv().unwrap().calls.len(), 3);
}

/// The two threads together, from blocks to an answer.
#[test]
fn the_worker_solves_beside_the_samples_and_ends_with_its_feed() {
    let state = Arc::new(Mutex::new(SdrMetrics::fixture()));
    let (tx, rx) = crossbeam_channel::unbounded();
    let rate = 2.5e6;
    for (n, c) in air(rate, CENTRE_HZ, 0.0).chunks(65_536).enumerate() {
        tx.send(StreamBlock {
            seq: n as u64,
            gap_before: false,
            bytes: bytes(c),
            first_pair: n as u64 * 65_536,
            centre_hz: CENTRE_HZ,
            rate_hz: rate,
        })
        .unwrap();
    }
    let worker = CastawayWorker::new(rx, Arc::clone(&state), geometry());
    let thread = std::thread::spawn(move || worker.run());
    drop(tx);
    let begun = Instant::now();
    while !thread.is_finished() && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(thread.is_finished());
    thread.join().unwrap();
    assert!(state.lock().unwrap().castaway.feed.load.is_some());
}

/// The risings said are the ones the made-up fleet then has.
#[test]
fn the_next_to_rise_do_rise() {
    let fleet = Fleet::new(6);
    let place = (47.497, 19.04);
    let l = Listener {
        fleet: &fleet,
        place,
        crystal: |_| 1.0,
        open: |_, _| 0.5,
        seed: 2,
    };
    let end = 3.0 * 3600.0;
    let calls = l.calls(0.0, end);
    let s = solve(&calls, &[Span { from: 0.0, to: end }]);
    let rises = Answer::new(s, end).rises;
    assert!(rises.len() > 10);
    assert!(rises.windows(2).all(|r| r[0].t <= r[1].t));
    let watcher = Watcher::new(place);
    for r in rises.iter().take(10) {
        let look = |t| watcher.look(fleet.at(r.satellite as usize - 2, t));
        assert!(look(r.t - 30.0).elevation_deg < 0.0, "{r:?}");
        assert!(look(r.t + 30.0).elevation_deg > 0.0, "{r:?}");
        let off = (look(r.t).bearing_deg - r.bearing_deg + 540.0) % 360.0 - 180.0;
        assert!(off.abs() < 2.0, "{r:?}");
    }
}

#[test]
fn verdict_names_the_reason_a_radio_cannot() {
    let r2 = crate::hardware::native::airspy::caps();
    assert_eq!(verdict(&r2), Ok(()));
    assert_eq!(verdict(&crate::hardware::native::hackrf::caps()), Ok(()));
    let hf = crate::hardware::native::airspyhf::observer_caps();
    assert!(verdict(&hf).unwrap_err().contains("1626.27 MHz"));
    let traces = DeviceCapabilities {
        acquisition: AcquisitionKind::PowerTrace,
        ..r2.clone()
    };
    assert!(verdict(&traces).unwrap_err().contains("IQ samples"));
    let slow = DeviceCapabilities {
        sample_rates: vec![768_000.0],
        sample_rate_max_hz: 768_000.0,
        ..r2
    };
    assert!(verdict(&slow).unwrap_err().contains("needs 1 MS/s"));
}

/// What a second of the band costs, by hand:
/// `cargo test --release -p monas what_the_worker_costs -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn what_the_worker_costs() {
    for rate in [2.5e6, 10.0e6, 20.0e6] {
        let iq = air(rate, CENTRE_HZ, 0.0);
        let mut b = Bench::new();
        for _ in 0..20 {
            b.push(&iq, CENTRE_HZ, rate);
        }
        // Its own reading: making the bytes is not its work.
        println!("{rate}: {:.3} of a core", b.session.load.unwrap());
    }
}
