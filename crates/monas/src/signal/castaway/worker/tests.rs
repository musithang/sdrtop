// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use std::time::Duration;

use monas_dsp::{nco::Nco, resample::Resampler, testkit::Rng};
use monas_iridium::testing::{add, frame, Sits, BROADCAST_A, CALL_A};
use monas_iridium::{sub_band_hz, Broadcast, Message, RingCall, Says, SAMPLES_PER_SYMBOL};
use num_complex::Complex;

use super::super::channel::ratio;
use super::super::testing::{Fleet, Listener};
use super::super::time::{self, Moved};
use super::*;
use crate::geo::ellipsoid::Watcher;
use crate::hardware::SampleFormat;

/// A quarter of a megahertz under the channel, as at a radio's least rate.
const CENTRE_HZ: u64 = 1_626_020_833;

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
    let mut out = burst(rate, centre_hz, RING_CHANNEL_HZ + offset_hz, AT_S, &CALL_A);
    let mut rng = Rng::new(5);
    for z in &mut out {
        let (a, b) = rng.normal_pair();
        *z += Complex::new(a as f32, b as f32) * 0.01;
    }
    out
}

/// A fifth of a second with nothing in it but `says`, `at_s` into it at
/// `at_hz`.
fn burst(
    rate: f64,
    centre_hz: u64,
    at_hz: f64,
    at_s: f64,
    says: &impl Message,
) -> Vec<Complex<f32>> {
    let slow = monas_iridium::RATE_HZ;
    let mut x = vec![Complex::default(); (0.2 * slow) as usize];
    let sits = Sits {
        at: at_s * slow,
        offset_hz: 0.0,
        drift_hz_s: 0.0,
        phase: 0.2,
        energy: 0.1,
    };
    add(&mut x, &frame(says, 200, 1), sits);
    let (down, up) = ratio(rate, monas_iridium::RATE_HZ);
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
    Nco::new(at_hz - centre_hz as f64, rate).mix_into(wide, &mut out);
    out
}

/// A session, its state, and the end the solver would take jobs from.
struct Bench {
    session: Session,
    state: Mutex<SdrMetrics>,
    jobs: Feed<Job>,
    slices: Feed<Slice>,
    ears: Ears,
    origin: Instant,
    seq: u64,
    pair: u64,
    steady: f64,
    asleep: f64,
}

impl Bench {
    fn new() -> Self {
        let (tx, jobs) = crossbeam_channel::bounded(1);
        let (look, slices) = crossbeam_channel::bounded(4);
        Self {
            session: Session::new(geometry(), tx, look),
            state: Mutex::new(SdrMetrics::fixture()),
            jobs,
            slices,
            // As much of a core as it takes: a test's outcome is not the machine's.
            ears: Ears::with_share(f64::INFINITY),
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
            for slice in self.slices.try_iter() {
                self.ears.work(slice, &self.state);
            }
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

/// Most calls 1 dB under the noise cannot be read, and are kept as found.
#[test]
fn a_call_too_weak_to_read_is_kept_with_its_time_and_pitch() {
    let mut b = Bench::new();
    let clean = burst(1e6, CENTRE_HZ, RING_CHANNEL_HZ + 3_000.0, AT_S, &CALL_A);
    let mut rng = Rng::new(21);
    for _ in 0..12 {
        let weak: Vec<_> = clean
            .iter()
            .map(|z| {
                let (re, im) = rng.normal_pair();
                z + Complex::new(re as f32, im as f32) * 0.5
            })
            .collect();
        b.push(&weak, CENTRE_HZ, 1e6);
    }
    // Its message can pass for a second word, a quarter of the symbol rate
    // higher; that one falls on no satellite's beat.
    let (words, others): (Vec<Word>, Vec<Word>) =
        b.session.words.iter().partition(|w| w.offset_hz < 6_000.0);
    assert!((6..=12).contains(&words.len()), "{words:?}");
    for w in others {
        assert!((w.offset_hz - 9_250.0).abs() < 150.0, "{w:?}");
    }
    let length = clean.len() as f64 / 1e6;
    let first = words[0].t.rem_euclid(length);
    for w in words {
        assert!((w.offset_hz - 3_000.0).abs() < 60.0, "{w:?}");
        assert!((w.t.rem_euclid(length) - first).abs() < 1e-4, "{w:?}");
        assert!((-4.0..3.0).contains(&w.level_db), "{w:?}");
    }
}

#[test]
fn a_rate_no_small_ratio_reaches_is_met_within_a_millionth() {
    assert_eq!(ratio(2.4e6, 250e3), (5, 48));
    assert_eq!(ratio(10.0e6, 250e3), (1, 40));
    for rate in [1.024e6, 2.048e6, 3.2e6, 61.44e6, 2_083_333.0] {
        let (up, down) = ratio(rate, monas_iridium::RATE_HZ);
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
        words: Vec::new(),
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
    let s = super::super::solve(&calls, &[Span { from: 0.0, to: end }]);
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

#[test]
fn the_tuning_keeps_the_ring_channel_at_every_rate() {
    for rate in [
        1.0e6, 1.024e6, 2.048e6, 2.4e6, 2.5e6, 3.2e6, 6e6, 10e6, 20e6,
    ] {
        let centre = centre_hz(rate);
        for off in [-4_000, 0, 4_000] {
            let tuned = centre.saturating_add_signed(off);
            assert_eq!(readiness(tuned, rate), Readiness::Listening, "{rate}");
        }
        let dc = (RING_CHANNEL_HZ - centre as f64).abs();
        assert!(dc + RING.kept_hz() <= WHOLE * rate, "{rate}");
        assert!(dc > 2.0 * RING.kept_hz(), "{rate}: {dc}");
        let reached = |r| {
            (1..=30)
                .filter(|n| ears::reaches(centre_hz(r), r, *n, 36_000.0))
                .count()
        };
        let least = match rate {
            r if r < 1.9e6 => 0,
            r if r < 2.4e6 => 2,
            r if r < 3.2e6 => 3,
            r if r < 6e6 => 5,
            r if r < 10e6 => 11,
            r if r < 20e6 => 20,
            _ => 28,
        };
        assert!(reached(rate) >= least, "{rate}: {}", reached(rate));
    }
}

/// A call `t` seconds in that names a sub-band.
fn naming(t: f64, sub_band: u8, offset_hz: f64) -> Call {
    Call {
        t,
        satellite: CALL_A.satellite,
        beam: 1,
        km: [0.0; 3],
        position: CALL_A.position(),
        offset_hz,
        level_db: None,
        beacon: Some(super::super::Beacon {
            interval: 48,
            slot: 0,
            sub_band,
        }),
    }
}

#[test]
fn it_listens_where_the_calls_point() {
    let rate = 2.4e6;
    let mut calls = vec![naming(10.0, 27, 0.0); 9];
    // Out of reach, however often it is named.
    calls.extend(vec![naming(500.0, 8, 0.0); 9]);
    calls.extend(vec![naming(501.0, 28, 9_000.0); 2]);
    calls.extend(vec![naming(502.0, 30, -7_000.0); 3]);
    calls.push(naming(503.0, 28, 8_000.0));
    calls.push(naming(503.0, 28, 8_000.0));
    calls.push(naming(504.0, 29, 0.0));
    let got = ears::pick(&calls, centre_hz(rate), rate, 510.0);
    assert_eq!(got, Some((28, 8_000.0)));
    assert_eq!(ears::pick(&calls, centre_hz(rate), rate, 900.0), None);
}

/// UTC at the bench's zero, for frame `count` to begin with the band.
fn begun(b: &Bench, count: u32) -> f64 {
    time::utc(count) - b.steady
}

/// A band with a ring call that names sub-band 28, and `n` broadcasts there,
/// from `count` on, one to a piece of three frames.
fn telling(b: &mut Bench, rate: f64, count: u32, n: u32) {
    let centre = centre_hz(rate);
    let offset = 11_000.0;
    let call = RingCall {
        broadcast_sub_band: 28,
        ..CALL_A
    };
    let piece = (0.27 * rate) as usize;
    let mut rng = Rng::new(8);
    let mut noisy = |mut x: Vec<Complex<f32>>| {
        x.resize(piece, Complex::default());
        for z in &mut x {
            let (a, b) = rng.normal_pair();
            *z += Complex::new(a as f32, b as f32) * 0.01;
        }
        x
    };
    let word = |s: f64| s - (TONE * SAMPLES_PER_SYMBOL) as f64 / monas_iridium::RATE_HZ;
    let ring = burst(rate, centre, RING_CHANNEL_HZ + offset, 0.01, &call);
    b.push(&noisy(ring), centre, rate);
    let (low, _) = sub_band_hz(28).unwrap();
    for i in 0..n {
        let count = count + 3 * (i + 1);
        let says = Broadcast {
            satellite: CALL_A.satellite,
            slot: i % 2 == 1,
            sub_band: 28,
            says: Says::Time(count),
            ..BROADCAST_A
        };
        // On its outermost channels too, and 8 ms on its way.
        let at_hz = low + 20_833.0 + 41_667.0 * f64::from(i * 7 % 8) + offset;
        let at_s = time::sent(count, says.slot) - time::utc(count) + 0.008;
        let x = burst(rate, centre, at_hz, word(at_s), &says);
        b.push(&noisy(x), centre, rate);
    }
    b.push(&noisy(Vec::new()), centre, rate);
}

const COUNT: u32 = 643_975_381;

#[test]
fn the_time_comes_out_of_a_band_of_calls_and_broadcasts() {
    for rate in [2.4e6, 10e6] {
        let mut b = Bench::new();
        let zero = begun(&b, COUNT);
        telling(&mut b, rate, COUNT, 5);
        let c = b.state();
        let t = c.telling;
        assert_eq!((c.calls, t.named, t.in_reach), (1, 1, 1), "{rate}");
        // Three are all it takes: the rest are not listened for.
        assert_eq!((t.broadcasts, t.times), (3, 3), "{rate}");
        let clock = t.clock.unwrap().unwrap();
        assert!((clock.zero - zero).abs() < 1e-3, "{}", clock.zero - zero);
        assert_eq!((clock.frames, clock.satellite), (3, CALL_A.satellite));
        assert!(!b.session.looked && t.wanted(599.0) && !t.wanted(601.0));
    }
}

#[test]
fn a_count_from_before_its_zero_gives_no_time() {
    let mut b = Bench::new();
    telling(&mut b, 2.4e6, 5_000, 3);
    assert_eq!(b.state().telling.clock, Some(Err(Moved)));
}

#[test]
fn the_time_gives_way_before_the_ring_calls() {
    let mut b = Bench::new();
    // Which it takes a while to get over.
    b.session.load = Some(1e6);
    telling(&mut b, 2.4e6, COUNT, 5);
    let c = b.state();
    assert!(c.telling.gave_way && c.telling.clock.is_none());
    assert_eq!((c.calls, c.telling.broadcasts), (1, 0));
    // A block lost while it was looked for counts as much.
    let mut b = Bench::new();
    telling(&mut b, 2.4e6, COUNT, 1);
    assert!(b.session.looked && !b.state().telling.gave_way);
    b.seq += 3;
    b.pair += 65_536 * 3;
    b.push(&[Complex::default(); 65_536], centre_hz(2.4e6), 2.4e6);
    assert!(b.state().telling.gave_way && !b.session.looked);
}

#[test]
fn a_night_with_no_broadcast_in_reach_says_so() {
    let mut b = Bench::new();
    b.push(&air(2.4e6, CENTRE_HZ, 0.0), CENTRE_HZ, 2.4e6);
    b.push(&vec![Complex::default(); 240_000], CENTRE_HZ, 2.4e6);
    let t = b.state().telling;
    let reached = ears::reaches(CENTRE_HZ, 2.4e6, CALL_A.broadcast_sub_band, 0.0);
    assert!(!reached, "sub-band {}", CALL_A.broadcast_sub_band);
    assert_eq!((t.named, t.in_reach), (1, 0));
    assert!(!b.session.looked);
}

#[test]
fn a_forgotten_night_forgets_the_time() {
    let mut b = Bench::new();
    telling(&mut b, 2.4e6, COUNT, 4);
    assert!(b.state().telling.clock.is_some());
    b.state.lock().unwrap().castaway.forget();
    b.push(&[Complex::default(); 65_536], centre_hz(2.4e6), 2.4e6);
    assert!(b.state().telling.clock.is_none());
    // What was read before is not counted to the new night's three.
    telling(&mut b, 2.4e6, COUNT + 500, 2);
    assert!(b.state().telling.clock.is_none());
}

/// Not a test of anything but the cost, which it prints.
#[test]
#[ignore = "a measurement: run in release"]
fn what_looking_for_the_time_costs() {
    for rate in [2.4e6, 2.5e6, 10e6] {
        let mut b = Bench::new();
        telling(&mut b, rate, COUNT, 1);
        let mut rng = Rng::new(3);
        let mut ears = Ears::with_share(f64::MAX);
        let iq: Vec<Complex<f32>> = (0..65_536)
            .map(|_| {
                let (a, b) = rng.normal_pair();
                Complex::new(a as f32, b as f32)
            })
            .collect();
        let began = Instant::now();
        let blocks = (4.0 * rate / 65_536.0) as u64;
        for n in 0..blocks {
            let slice = Slice {
                night: 0,
                iq: iq.clone(),
                first_pair: n * 65_536,
                centre_hz: centre_hz(rate),
                rate_hz: rate,
                zero: 0.0,
                band: (28, 0.0),
            };
            ears.work(slice, &b.state);
        }
        let share = began.elapsed().as_secs_f64() / (blocks as f64 * 65_536.0 / rate);
        println!("{rate}: {:.3} of a core for noise alone", share);
    }
}

/// What is heard in a recording of our own (`ci16_le`, at `CASTAWAY_IQ`, tuned
/// to `CASTAWAY_CENTRE` at `CASTAWAY_RATE`), call by call. The ring channel as
/// the decoder gets it goes to `CASTAWAY_RING`, as pairs of `f32`.
#[test]
#[ignore = "needs a recording: CASTAWAY_IQ"]
fn what_a_recording_has_in_it() {
    use std::io::{Read, Write};
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n}"));
    let mut file = std::fs::File::open(var("CASTAWAY_IQ")).unwrap();
    let mut out = std::env::var("CASTAWAY_RING")
        .ok()
        .map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
    let (centre, rate): (u64, f64) = (
        var("CASTAWAY_CENTRE").parse().unwrap(),
        var("CASTAWAY_RATE").parse().unwrap(),
    );
    let tuned = (centre, rate, 0);
    let mut down = super::super::channel::Down::new(
        RING.middle_hz,
        RING.kept_hz(),
        monas_iridium::RATE_HZ,
        tuned,
    );
    let mut receiver = monas_iridium::Receiver::<RingCall>::new(monas_iridium::Search {
        centre_hz: 0.0,
        half_width_hz: RING.half_width_hz,
    })
    .unwrap();
    let mut calls = Vec::new();
    let (mut raw, mut low, mut given) = (vec![0u8; 1 << 22], Vec::new(), 0);
    loop {
        let n = file.read(&mut raw).unwrap();
        if n == 0 {
            break;
        }
        let v = |b: [u8; 2]| f32::from(i16::from_le_bytes(b)) / 16384.0;
        let iq: Vec<Complex<f32>> = raw[..n]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| Complex::new(v([b[0], b[1]]), v([b[2], b[3]])))
            .collect();
        down.push(&iq, &mut low);
        if let Some(out) = &mut out {
            for z in &low {
                out.write_all(&z.re.to_le_bytes()).unwrap();
                out.write_all(&z.im.to_le_bytes()).unwrap();
            }
        }
        receiver.push(given, &low, &mut |h| {
            calls.push(Call::new(&h, down.pair(h.evidence.word_at) / rate, RING_CHANNEL_HZ));
            let (c, e) = (h.call, h.evidence);
            println!(
                "{:9.4} s  SV {:3} beam {:2}  {:+7.0} Hz  {:4.1} dB  doubt {:.3}  {:?}  sub-band {}",
                down.pair(e.word_at) / rate,
                c.satellite,
                c.beam,
                e.offset_hz,
                e.es_n0_db,
                e.doubt,
                e.rounds,
                c.broadcast_sub_band,
            );
        });
        given += low.len() as u64;
    }
    println!("{:?}", receiver.stats());
    let unread = receiver.take_unread().into_iter();
    let words: Vec<Word> = unread
        .map(|u| Word {
            t: down.pair(u.word_at) / rate,
            offset_hz: u.offset_hz,
            level_db: u.es_n0_db,
        })
        .collect();
    let s = super::super::rhythm::sort(&calls, &words);
    println!("read wrong: {:?}", s.misread);
    for (n, known) in &s.words {
        println!("SV {n}: {} of {} unread are its", known.len(), words.len());
    }
    for w in words
        .iter()
        .filter(|w| !s.words.values().flatten().any(|k| k == *w))
    {
        println!("nobody's: {w:?}");
    }
}
