// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The stream: samples in, calls out.
//!
//! Every 16 symbols the last 64 are looked at as a spectrum. A burst opens
//! with 64 symbols of plain tone, so somewhere it fills one window and stands
//! up in it as a single line, 18 dB further over the noise than its symbols
//! do. Each such line is tried as a burst. A line that is still there 64
//! symbols later is a carrier and not a call, and costs nothing more.

use std::collections::VecDeque;
use std::sync::Arc;

use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::call::RingCall;
use crate::code::Map;
use crate::decode::{decode, Decoded};
use crate::sync::{Burst, REACH};
use crate::{ALL, HEAD, RATE_HZ, SAMPLES_PER_SYMBOL as SPS, TONE, WORD};

/// Samples in a window: the tone.
const WINDOW: usize = TONE * SPS;
/// Samples from one window to the next.
const HOP: usize = 16 * SPS;
/// Points of its spectrum, 244 Hz apart.
const POINTS: usize = 1024;
/// How far over the mean noise a line stands to be tried. Noise alone does it
/// about once in a hundred seconds; a call at the lowest level it can be read
/// at stands at a hundred.
const LINE: f32 = 20.0;
/// Windows after a line's in which it must be gone.
const GONE: usize = TONE * SPS / HOP;
/// Windows kept: one before a line's, its own, and up to where it is gone.
const KEPT: usize = GONE + 2;
/// How far a burst's start may be from its window's, in samples.
const SLACK: usize = HOP + HOP / 4;
/// Samples kept before a line's window.
const BEFORE: usize = SLACK + REACH * SPS;
/// Samples after a window's start that its burst may need.
const NEEDS: usize = SLACK + (ALL + REACH) * SPS + 2;
/// The most noise on a call's symbols against that on its tone and word. Over
/// this the 48 symbols are not the ones read.
const SPREAD: f32 = 2.2;
/// A call that is likelier than this to be a wrong one is not reported.
const DOUBT: f32 = 0.05;

/// Where in the band to look, from the middle of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    pub centre_hz: f64,
    /// A satellite passing is up to 36 kHz off; the crystal adds its own.
    pub half_width_hz: f64,
}

/// The band is wider than the samples hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchError;

/// What reading a call cost, and where it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evidence {
    /// The sample the word's first symbol is centred on, counted as the
    /// samples pushed were. Between samples as a rule.
    pub word_at: f64,
    /// Hertz from the middle of the band, at that sample's burst.
    pub offset_hz: f64,
    /// A symbol's energy over the noise in one hertz, from the tone and word.
    pub es_n0_db: f32,
    /// A symbol's energy, on the scale of the samples' power.
    pub energy: f32,
    /// The word against the one it should be, 1 for no difference.
    pub word_match: f32,
    /// How far the symbols lie from their four phases, rms.
    pub phase_error_deg: f32,
    /// Of the call's 96 bits, how many a plain decision had wrong.
    pub repaired: u32,
    /// Times the call was gone through until it settled. `None` where it did
    /// not, and the call is the best of all that were tried.
    pub rounds: Option<u32>,
    /// How likely it is, by the samples, that a call near this one was sent
    /// and not this one.
    pub doubt: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub call: RingCall,
    pub evidence: Evidence,
}

/// What became of every line that stood up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Lines tried.
    pub lines: u64,
    /// Of those, the ones a satellite's word came after.
    pub words: u64,
    /// Words whose call could not be read, or read as nothing that can be.
    pub unread: u64,
    /// Calls.
    pub calls: u64,
}

pub struct Receiver {
    fft: Arc<dyn Fft<f32>>,
    /// Points of the spectrum that are looked at, from the lowest frequency.
    band: Vec<usize>,
    spectra: VecDeque<Vec<f32>>,
    samples: Vec<Complex<f32>>,
    /// The count of `samples[0]`.
    first: u64,
    /// The next window's start.
    window: u64,
    /// Starts of windows whose lines wait for the rest of their burst.
    waiting: VecDeque<(u64, f64)>,
    map: Map,
    last: VecDeque<(f64, f64)>,
    stats: Stats,
    room: Vec<Complex<f32>>,
}

impl Receiver {
    pub fn new(search: Search) -> Result<Self, SearchError> {
        let edge = search.centre_hz.abs() + search.half_width_hz;
        if !(edge <= RATE_HZ / 2.0 - 17_500.0 && search.half_width_hz >= 1_000.0) {
            return Err(SearchError);
        }
        let step = RATE_HZ / POINTS as f64;
        let low = ((search.centre_hz - search.half_width_hz) / step).round() as i64;
        let high = ((search.centre_hz + search.half_width_hz) / step).round() as i64;
        Ok(Self {
            fft: FftPlanner::new().plan_fft_forward(POINTS),
            band: (low..=high)
                .map(|k| k.rem_euclid(POINTS as i64) as usize)
                .collect(),
            spectra: VecDeque::new(),
            samples: Vec::new(),
            first: 0,
            window: 0,
            waiting: VecDeque::new(),
            map: Map::default(),
            last: VecDeque::new(),
            stats: Stats::default(),
            room: vec![Complex::default(); POINTS],
        })
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Take `samples`, the first of which is number `first` of the stream. A
    /// number that does not follow on is a hole: what was before it is
    /// finished, and nothing is read across.
    pub fn push(&mut self, first: u64, samples: &[Complex<f32>], heard: &mut impl FnMut(Heard)) {
        if first != self.first + self.samples.len() as u64 {
            self.finish(heard);
            self.first = first;
            self.window = first;
        }
        let whole = |z: &Complex<f32>| {
            if z.is_finite() {
                *z
            } else {
                Complex::default()
            }
        };
        self.samples.extend(samples.iter().map(whole));
        let end = self.first + self.samples.len() as u64;
        while self.window + WINDOW as u64 <= end {
            self.look();
            self.window += HOP as u64;
            self.settle(end, heard);
        }
        self.settle(end, heard);
        let oldest = self
            .waiting
            .front()
            .map_or(self.window, |w| w.0)
            .min(self.window)
            .saturating_sub((KEPT * HOP + BEFORE) as u64);
        // Dropped in large pieces, so little is moved.
        let old = oldest.saturating_sub(self.first) as usize;
        if old > 1 << 14 {
            self.samples.drain(..old);
            self.first += old as u64;
        }
    }

    /// No more follows on: read what is whole, and forget the rest.
    pub fn finish(&mut self, heard: &mut impl FnMut(Heard)) {
        for _ in 0..GONE {
            // As if it went on as it was: a carrier is still there, and a
            // burst that is whole has its tone behind it.
            let last = self.spectra.back().cloned();
            self.spectra
                .push_back(last.unwrap_or_else(|| vec![0.0; self.band.len() + 1]));
            self.lines();
            self.window += HOP as u64;
        }
        self.settle(u64::MAX, heard);
        self.first += self.samples.len() as u64;
        self.window = self.first;
        self.samples.clear();
        self.spectra.clear();
        self.last.clear();
    }

    /// The spectrum of the window at `self.window`, and the noise in it.
    fn look(&mut self) {
        let from = (self.window - self.first) as usize;
        self.room[..WINDOW].copy_from_slice(&self.samples[from..from + WINDOW]);
        self.room[WINDOW..].fill(Complex::default());
        self.fft.process(&mut self.room);
        let mut lines: Vec<f32> = self.band.iter().map(|k| self.room[*k].norm_sqr()).collect();
        // The noise from the quiet quarter of the band, which a call beside
        // this one does not reach: a quarter of all values of noise are under
        // 0.2877 of its mean.
        let mut sorted = lines.clone();
        let quarter = sorted.len() / 4;
        let floor = *sorted.select_nth_unstable_by(quarter, f32::total_cmp).1 / 0.2877;
        // Kept beside the powers and not divided out: a strong burst raises
        // its own window's floor, and would look weaker where it is whole.
        lines.push(floor);
        self.spectra.push_back(lines);
        self.lines();
    }

    /// Note the lines of the window that now has everything after it.
    fn lines(&mut self) {
        if self.spectra.len() < KEPT {
            // Before the first window there was nothing.
            if self.spectra.len() == KEPT - 1 {
                self.spectra.push_front(vec![0.0; self.band.len() + 1]);
            } else {
                return;
            }
        }
        let start = self.window as i64 - (GONE * HOP) as i64;
        let [before, here, after] = [0, 1, 2].map(|i| &self.spectra[i]);
        let gone = &self.spectra[1 + GONE];
        let about = |s: &[f32], k: usize| {
            s[k.saturating_sub(2)..(k + 3).min(s.len() - 1)]
                .iter()
                .fold(0f32, |a, b| a.max(*b))
        };
        let (floor, here_lines) = (here[here.len() - 1], &here[..here.len() - 1]);
        let (peak, most) =
            here_lines
                .iter()
                .enumerate()
                .fold((0, 0f32), |m, (k, v)| if *v > m.1 { (k, *v) } else { m });
        for (k, v) in here_lines.iter().enumerate() {
            // A strong line has lesser ones all along its foot, which fall
            // off with the square of the distance, and noise on top of them.
            // They are not bursts.
            let foot = 4.0 * most / (1.9 * k.abs_diff(peak) as f32).powi(2);
            if k != peak && *v <= foot {
                continue;
            }
            let stands = *v > 0.0
                && *v >= LINE * floor
                && *v >= about(here, k)
                && *v >= about(before, k)
                && *v > about(after, k)
                && about(gone, k) < 0.5 * v;
            if stands && start >= self.first as i64 {
                let side = |k: usize| here_lines.get(k).copied().unwrap_or(0.0).sqrt();
                let (a, c) = (side(k.wrapping_sub(1)), side(k + 1));
                let bend = a - 2.0 * v.sqrt() + c;
                let part = if bend < 0.0 {
                    0.5 * (a - c) / bend
                } else {
                    0.0
                };
                let point = self.band[k] as f64 + part as f64;
                let point = if point >= POINTS as f64 / 2.0 {
                    point - POINTS as f64
                } else {
                    point
                };
                self.waiting
                    .push_back((start as u64, point / POINTS as f64));
            }
        }
        self.spectra.pop_front();
    }

    /// Try the lines whose bursts are all here.
    fn settle(&mut self, end: u64, heard: &mut impl FnMut(Heard)) {
        while let Some(&(start, turns)) = self.waiting.front() {
            if start + NEEDS as u64 > end {
                break;
            }
            self.waiting.pop_front();
            self.stats.lines += 1;
            if let Some(h) = self.read(start, turns) {
                heard(h);
            }
        }
    }

    fn read(&mut self, start: u64, turns: f64) -> Option<Heard> {
        let from = start.saturating_sub(BEFORE as u64).max(self.first);
        let near = (start - from) as usize;
        let a = (from - self.first) as usize;
        let b = (a + near + NEEDS).min(self.samples.len());
        let mut burst = Burst::find(&self.samples[a..b], turns, near, SLACK)?;
        let word_at = |b: &Burst| from as f64 + b.at + (TONE * SPS) as f64;
        let seen = |last: &VecDeque<(f64, f64)>, at: f64, hz: f64| {
            last.iter()
                .any(|(t, f)| (t - at).abs() < (12 * SPS) as f64 && (f - hz).abs() < 600.0)
        };
        if seen(&self.last, word_at(&burst), burst.offset_hz()) {
            return None;
        }
        // Cut off by a hole or the end: a call is not made up from half of it.
        if burst.at + ((ALL - 1) * SPS) as f64 > (b - a) as f64 {
            return None;
        }
        self.stats.words += 1;
        let call = decode(&mut self.map, &mut burst)
            .filter(|d| d.spread <= SPREAD && d.doubt <= DOUBT)
            .and_then(|d| RingCall::from_info(d.blocks).map(|c| (c, d)));
        let Some((call, d)) = call else {
            self.stats.unread += 1;
            return None;
        };
        let at = word_at(&burst);
        let hz = burst.offset_hz();
        if seen(&self.last, at, hz) {
            return None;
        }
        self.last.push_back((at, hz));
        if self.last.len() > 16 {
            self.last.pop_front();
        }
        self.stats.calls += 1;
        Some(Heard {
            call,
            evidence: evidence(&d, at, hz, burst.energy()),
        })
    }
}

fn evidence(d: &Decoded, word_at: f64, offset_hz: f64, energy: f32) -> Evidence {
    let s = &d.symbols;
    let word = TONE..HEAD;
    let along: Complex<f32> = word.clone().map(|k| s.y[k] * d.sent[k].conj()).sum();
    let power: f32 = word.map(|k| s.y[k].norm_sqr()).sum();
    let off = (0..ALL)
        .map(|k| (s.y[k] * d.sent[k].conj()).arg().powi(2))
        .sum::<f32>()
        / ALL as f32;
    Evidence {
        word_at,
        offset_hz,
        es_n0_db: -10.0 * s.noise.max(1e-9).log10(),
        energy,
        word_match: along.norm() / (power * WORD.len() as f32).sqrt().max(f32::MIN_POSITIVE),
        phase_error_deg: off.sqrt().to_degrees(),
        repaired: d.repaired,
        rounds: d.rounds,
        doubt: d.doubt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{add, frame, Sits, CALL_A};
    use monas_dsp::testkit::{ragged, Rng};

    const SEARCH: Search = Search {
        centre_hz: 0.0,
        half_width_hz: 45_000.0,
    };

    fn sits(at: f64, offset_hz: f64, energy: f64) -> Sits {
        Sits {
            at,
            offset_hz,
            drift_hz_s: 0.0,
            phase: 0.3,
            energy,
        }
    }

    fn all(x: &[Complex<f32>]) -> (Vec<Heard>, Stats) {
        let mut r = Receiver::new(SEARCH).unwrap();
        let mut out = Vec::new();
        r.push(0, x, &mut |h| out.push(h));
        r.finish(&mut |h| out.push(h));
        (out, r.stats())
    }

    fn b_call() -> RingCall {
        RingCall {
            satellite: 25,
            beam: 5,
            ..CALL_A
        }
    }

    #[test]
    fn a_call_is_read_with_where_when_and_how_strong_it_was() {
        let mut x = Rng::new(1).noise(8000, 0.01);
        add(
            &mut x,
            &frame(&CALL_A, 32, 1),
            sits(2345.6, -31_234.0, 0.25),
        );
        let (heard, stats) = all(&x);
        assert_eq!(heard.len(), 1);
        let e = heard[0].evidence;
        assert_eq!(heard[0].call, CALL_A);
        assert!((e.word_at - (2345.6 + 640.0)).abs() < 0.3, "{e:?}");
        assert!((e.offset_hz + 31_234.0).abs() < 5.0, "{e:?}");
        assert!((e.es_n0_db - 14.0).abs() < 1.5, "{e:?}");
        assert!((e.energy - 0.25).abs() < 0.03, "{e:?}");
        assert!(e.word_match > 0.95 && e.repaired == 0 && e.doubt < 1e-3);
        assert_eq!(stats.calls, 1);
    }

    /// One symbol turned right over by a click, in a call that is otherwise
    /// clean: 43 of 20 000 real ones were like it.
    #[test]
    fn a_clean_call_with_one_symbol_struck_is_still_read() {
        for at in [HEAD, HEAD + 20, ALL - 1] {
            let mut x = Rng::new(9).noise(8000, 0.005);
            let mut f = frame(&CALL_A, 32, 1);
            f[at] = (f[at] + 2) & 3;
            add(&mut x, &f, sits(2000.0, 700.0, 1.0));
            assert_eq!(all(&x).0.first().map(|h| h.call), Some(CALL_A), "{at}");
        }
    }

    /// One point of the curve `examples/sensitivity.rs` draws, held: at this
    /// level the usual receiver reads one call in ten.
    #[test]
    fn a_call_at_4_db_is_read_nine_times_in_ten_and_never_wrong() {
        let mut rng = Rng::new(11);
        let (mut read, mut wrong) = (0, 0);
        for i in 0..60 {
            let mut x = rng.noise(5000, 10f64.powf(-0.4));
            let at = 1000.0 + 900.0 * rng.unit();
            add(
                &mut x,
                &frame(&CALL_A, 32, 2),
                sits(at, 1_300.0 * i as f64 - 38_000.0, 1.0),
            );
            for h in all(&x).0 {
                if h.call == CALL_A {
                    read += 1
                } else {
                    wrong += 1
                }
            }
        }
        assert!(read >= 52 && wrong == 0, "{read} read, {wrong} wrong of 60");
    }

    #[test]
    fn the_same_calls_come_out_whatever_the_blocks_going_in() {
        let mut x = Rng::new(2).noise(60_000, 0.2);
        for i in 0..8 {
            let call = RingCall { beam: i, ..CALL_A };
            let at = 900.0 + 7_013.3 * i as f64;
            add(
                &mut x,
                &frame(&call, 16, 3),
                sits(at, 9_000.0 * i as f64 - 30_000.0, 1.0),
            );
        }
        let (whole, _) = all(&x);
        assert_eq!(whole.len(), 8);
        let mut r = Receiver::new(SEARCH).unwrap();
        let (mut parts, mut from) = (Vec::new(), 0);
        for n in ragged(x.len(), 5) {
            r.push(from as u64, &x[from..from + n], &mut |h| parts.push(h));
            from += n;
        }
        r.finish(&mut |h| parts.push(h));
        assert_eq!(whole, parts);
    }

    #[test]
    fn a_steady_carrier_is_no_call_and_makes_no_work() {
        let mut x = Rng::new(3).noise(250_000, 0.1);
        for (n, x) in x.iter_mut().enumerate() {
            *x += Complex::from_polar(1.0, (n as f64 * 0.21) as f32 % std::f32::consts::TAU);
        }
        let (heard, stats) = all(&x);
        assert!(heard.is_empty());
        assert!(stats.lines <= 5 && stats.words == 0, "{stats:?}");
    }

    /// And a call beside it is still read.
    #[test]
    fn a_call_beside_a_carrier_is_read() {
        let mut x = Rng::new(4).noise(9000, 0.05);
        for (n, x) in x.iter_mut().enumerate() {
            *x += Complex::from_polar(0.5, (n as f64 * 0.8) as f32 % std::f32::consts::TAU);
        }
        add(&mut x, &frame(&CALL_A, 32, 1), sits(3000.0, -12_000.0, 1.0));
        assert_eq!(all(&x).0.first().map(|h| h.call), Some(CALL_A));
    }

    #[test]
    fn a_hole_costs_the_call_it_cuts_and_no_other() {
        let mut x = Rng::new(5).noise(20_000, 0.05);
        add(&mut x, &frame(&CALL_A, 32, 1), sits(2000.0, 5_000.0, 1.0));
        add(&mut x, &frame(&b_call(), 32, 1), sits(9000.0, 5_000.0, 1.0));
        let mut r = Receiver::new(SEARCH).unwrap();
        let mut out = Vec::new();
        // Cut in the middle of the first call's 48 symbols.
        r.push(0, &x[..3000], &mut |h| out.push(h));
        r.push(3500, &x[3500..], &mut |h| out.push(h));
        r.finish(&mut |h| out.push(h));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].call, b_call());
        assert!((out[0].evidence.word_at - 9640.0).abs() < 1.0);
    }

    #[test]
    fn of_two_calls_at_once_the_stronger_is_read_and_no_mixture() {
        let mut x = Rng::new(6).noise(9000, 0.01);
        add(&mut x, &frame(&CALL_A, 32, 1), sits(2500.0, 8_000.0, 1.0));
        add(
            &mut x,
            &frame(&b_call(), 32, 1),
            sits(2620.0, -4_000.0, 0.1),
        );
        let (heard, _) = all(&x);
        assert!(heard.iter().any(|h| h.call == CALL_A));
        assert!(heard.iter().all(|h| [CALL_A, b_call()].contains(&h.call)));
    }

    #[test]
    fn a_burst_with_the_same_opening_and_something_else_in_it_is_refused() {
        let mut rng = Rng::new(7);
        for _ in 0..20 {
            let mut f = frame(&CALL_A, 60, 0);
            f[HEAD..]
                .iter_mut()
                .for_each(|s| *s = rng.next_u64() as u8 & 3);
            let mut x = rng.noise(8000, 0.1);
            add(&mut x, &f, sits(2000.0, 0.0, 1.0));
            let (heard, stats) = all(&x);
            assert!(heard.is_empty(), "{heard:?}");
            assert_eq!((stats.words, stats.unread), (1, 1));
        }
    }

    #[test]
    fn nothing_and_nonsense_are_no_calls() {
        let nan = Complex::new(f32::NAN, f32::INFINITY);
        let mut clipped = Rng::new(8).noise(20_000, 50.0);
        clipped.iter_mut().for_each(|z| {
            *z = Complex::new(z.re.clamp(-1.0, 1.0), z.im.clamp(-1.0, 1.0));
        });
        for x in [vec![Complex::default(); 20_000], vec![nan; 20_000], clipped] {
            assert_eq!(all(&x).0, vec![]);
        }
        assert_eq!(all(&[]).0, vec![]);
    }

    #[test]
    fn a_band_the_samples_do_not_hold_is_refused() {
        let wide = Search {
            half_width_hz: 120_000.0,
            ..SEARCH
        };
        assert!(Receiver::new(wide).is_err());
        let nan = Search {
            centre_hz: f64::NAN,
            ..SEARCH
        };
        assert!(Receiver::new(nan).is_err());
    }
}
