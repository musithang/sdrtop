// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sideband's automatic notch: a steady carrier inside the passband (a
//! tuning-up station, a broadcaster's whistle, a Morse signal beside a
//! voice) found and taken out, the voice left alone.
//!
//! **What is a carrier.** A line in the passband's spectrum standing
//! [`OVER_MEDIAN`] over the passband's median and over its own
//! surroundings past its main lobe, at the same frequency within
//! [`SAME_HZ`], in [`HELD`] of the last [`FRAMES`] spectra: some 1.2 s held
//! still. A voice's harmonics move with its pitch from syllable to
//! syllable and are never held that long; a whistled vowel would be.
//!
//! **Where it is.** The spectrum's peak gives the bin, and the turn of the
//! bin's phase from one spectrum to the next gives the frequency inside
//! it: a steady tone turns by `2π f N / rate` between frames `N` samples
//! apart. A strong carrier is placed to a fraction of a hertz, so a notch
//! [`WIDTH_HZ`] wide sits on it and takes it 30 dB and more down.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// Samples per spectrum: 85 ms at a sideband's 12 kS/s, bins of 12 Hz.
const SIZE: usize = 1024;
/// The spectra a carrier is judged over, and how many must hold it.
const FRAMES: usize = 16;
const HELD: usize = 14;
/// How far over the passband's median a line stands to count, power.
const OVER_MEDIAN: f64 = 20.0;
/// How near two frames' lines are to be one carrier, Hz.
const SAME_HZ: f64 = 3.0;
/// The notch's width, Hz, at 3 dB.
const WIDTH_HZ: f64 = 20.0;
/// The faintest line looked at, as a share of the passband's strongest:
/// 60 dB under it, power.
const AUDIBLE: f64 = 1e-6;
/// The most carriers taken out at once.
const MOST: usize = 3;

/// One notch: a zero on the carrier and a pole just inside it, so only the
/// carrier's few hertz are taken.
#[derive(Clone, Debug)]
struct Notch {
    hz: f64,
    turn: Complex<f64>,
    pole: Complex<f64>,
    x1: Complex<f64>,
    y1: Complex<f64>,
}

impl Notch {
    fn new(hz: f64, rate: f64) -> Self {
        let mut n = Self {
            hz,
            turn: Complex::new(1.0, 0.0),
            pole: Complex::new(1.0, 0.0),
            x1: Complex::new(0.0, 0.0),
            y1: Complex::new(0.0, 0.0),
        };
        n.retune(hz, rate);
        n
    }

    fn retune(&mut self, hz: f64, rate: f64) {
        let r = 1.0 - PI * WIDTH_HZ / rate;
        self.hz = hz;
        self.turn = Complex::from_polar(1.0, TAU * hz / rate);
        self.pole = self.turn * r;
    }

    fn run(&mut self, x: Complex<f64>) -> Complex<f64> {
        let y = x - self.turn * self.x1 + self.pole * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// Finds the steady carriers between two frequencies of a complex signal
/// and takes them out of it, block after block.
pub struct AutoNotch {
    rate_hz: f64,
    /// The passband, Hz, signed: a lower sideband's lies under zero.
    lo_hz: f64,
    hi_hz: f64,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    frame: Vec<Complex<f32>>,
    previous: Option<Vec<Complex<f32>>>,
    /// Each recent spectrum's lines: Hz and power.
    lines: std::collections::VecDeque<Vec<(f64, f64)>>,
    notches: Vec<Notch>,
}

impl AutoNotch {
    /// For a signal at `rate_hz` whose passband runs from `lo_hz` to
    /// `hi_hz`.
    pub fn new(rate_hz: f64, lo_hz: f64, hi_hz: f64) -> Self {
        let window = (0..SIZE)
            .map(|i| (0.5 - 0.5 * (TAU * i as f64 / SIZE as f64).cos()) as f32)
            .collect();
        Self {
            rate_hz,
            lo_hz,
            hi_hz,
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            window,
            frame: Vec::with_capacity(SIZE),
            previous: None,
            lines: std::collections::VecDeque::with_capacity(FRAMES),
            notches: Vec::new(),
        }
    }

    /// The carriers taken out now, Hz, signed as the passband is.
    pub fn notched_hz(&self) -> Vec<f64> {
        self.notches.iter().map(|n| n.hz).collect()
    }

    /// Take the carriers out of `x` in place, and look for them in it.
    pub fn process(&mut self, x: &mut [Complex<f32>]) {
        for z in x.iter_mut() {
            self.frame.push(*z);
            if self.frame.len() == SIZE {
                self.look();
            }
            if !self.notches.is_empty() {
                let mut v = Complex::new(f64::from(z.re), f64::from(z.im));
                for n in &mut self.notches {
                    v = n.run(v);
                }
                *z = Complex::new(v.re as f32, v.im as f32);
            }
        }
    }

    /// Forget what was heard.
    pub fn reset(&mut self) {
        self.frame.clear();
        self.previous = None;
        self.lines.clear();
        self.notches.clear();
    }

    fn look(&mut self) {
        let mut spectrum: Vec<Complex<f32>> = self
            .frame
            .iter()
            .zip(&self.window)
            .map(|(z, &w)| z * w)
            .collect();
        self.frame.clear();
        self.fft.process(&mut spectrum);
        let bin = self.rate_hz / SIZE as f64;
        let hz_of = |k: usize| {
            if k < SIZE / 2 {
                k as f64 * bin
            } else {
                (k as f64 - SIZE as f64) * bin
            }
        };
        let inside: Vec<usize> = (0..SIZE)
            .filter(|&k| (self.lo_hz..=self.hi_hz).contains(&hz_of(k)))
            .collect();
        let power = |k: usize| f64::from(spectrum[k].norm_sqr());
        let mut found = Vec::new();
        if inside.len() >= 8 {
            let mut p: Vec<f64> = inside.iter().map(|&k| power(k)).collect();
            p.sort_by(f64::total_cmp);
            let median = p[p.len() / 2].max(f64::MIN_POSITIVE);
            // Nothing 60 dB under the passband's strongest line: the AGC
            // brings that one to half of full scale, and this one would be
            // heard at nothing.
            let least = p[p.len() - 1] * AUDIBLE;
            for &k in &inside {
                let (left, right) = ((k + SIZE - 1) % SIZE, (k + 1) % SIZE);
                let here = power(k);
                if here < OVER_MEDIAN * median.max(least)
                    || here < power(left)
                    || here <= power(right)
                {
                    continue;
                }
                // And over its own surroundings, past its main lobe: a
                // window's sidelobes stand among sidelobes as loud.
                let around = [3, 4, 5]
                    .iter()
                    .flat_map(|&d| [(k + d) % SIZE, (k + SIZE - d) % SIZE])
                    .map(power)
                    .sum::<f64>()
                    / 6.0;
                if here < OVER_MEDIAN * around {
                    continue;
                }
                // The turn since the last spectrum places it in its bin.
                let within = match &self.previous {
                    Some(prev) => {
                        let turn = (spectrum[k] * prev[k].conj()).arg() as f64;
                        turn / TAU
                    }
                    None => 0.0,
                };
                found.push((hz_of(k) + within * bin, here));
            }
        }
        self.previous = Some(spectrum);
        if self.lines.len() == FRAMES {
            self.lines.pop_front();
        }
        self.lines.push_back(found);
        self.judge();
    }

    /// The carriers the last spectra hold still, strongest first, and a
    /// notch on each: one already on a carrier moves with it, keeping
    /// what it holds.
    fn judge(&mut self) {
        let Some(newest) = self.lines.back() else {
            return;
        };
        let mut carriers: Vec<(f64, f64)> = Vec::new();
        for &(hz, p) in newest {
            let held: Vec<f64> = self
                .lines
                .iter()
                .filter_map(|frame| {
                    frame
                        .iter()
                        .find(|(f, _)| (f - hz).abs() <= SAME_HZ)
                        .map(|(f, _)| *f)
                })
                .collect();
            if held.len() >= HELD {
                let mean = held.iter().sum::<f64>() / held.len() as f64;
                if carriers.iter().all(|(f, _)| (f - mean).abs() > SAME_HZ) {
                    carriers.push((mean, p));
                }
            }
        }
        carriers.sort_by(|a, b| b.1.total_cmp(&a.1));
        carriers.truncate(MOST);
        let rate = self.rate_hz;
        let mut next = Vec::with_capacity(carriers.len());
        for (hz, _) in carriers {
            let kept = self
                .notches
                .iter()
                .position(|n| (n.hz - hz).abs() <= SAME_HZ);
            match kept {
                Some(i) => {
                    let mut n = self.notches.swap_remove(i);
                    n.retune(hz, rate);
                    next.push(n);
                }
                None => next.push(Notch::new(hz, rate)),
            }
        }
        self.notches = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 12_000.0;

    fn tone(
        hz: impl Fn(f64) -> f64,
        amplitude: impl Fn(f64) -> f64,
        secs: f64,
    ) -> Vec<Complex<f32>> {
        let mut phase = 0.0f64;
        (0..(secs * RATE) as usize)
            .map(|n| {
                let t = n as f64 / RATE;
                let z = Complex::from_polar(amplitude(t), phase);
                phase += TAU * hz(t) / RATE;
                Complex::new(z.re as f32, z.im as f32)
            })
            .collect()
    }

    fn add(a: &[Complex<f32>], b: &[Complex<f32>]) -> Vec<Complex<f32>> {
        a.iter().zip(b).map(|(x, y)| x + y).collect()
    }

    /// The amplitude of `hz` in `x`'s last second.
    fn level(x: &[Complex<f32>], hz: f64) -> f64 {
        let x = &x[x.len() - RATE as usize..];
        let s: Complex<f64> = x
            .iter()
            .enumerate()
            .map(|(n, z)| {
                Complex::new(f64::from(z.re), f64::from(z.im))
                    * Complex::from_polar(1.0, -TAU * hz * n as f64 / RATE)
            })
            .sum();
        s.norm() / x.len() as f64
    }

    fn db(r: f64) -> f64 {
        20.0 * r.max(1e-12).log10()
    }

    /// A voice keyed on and off at a syllable's rate.
    fn voice(hz: f64, secs: f64) -> Vec<Complex<f32>> {
        tone(
            |_| hz,
            |t| {
                if (TAU * 1.25 * t).sin() > -0.3 {
                    0.01
                } else {
                    0.0
                }
            },
            secs,
        )
    }

    /// **A steady carrier is taken out, the voice beside it is not**: on
    /// either sideband, a carrier as loud as the voice comes out at least
    /// 30 dB down after three seconds, the voice within a dB.
    #[test]
    fn a_steady_carrier_goes_and_the_voice_stays() {
        for side in [1.0, -1.0] {
            let (v, c) = (side * 1_000.0, side * 1_537.3);
            let mut x = add(&voice(v, 3.0), &tone(|_| c, |_| 0.01, 3.0));
            let before = (level(&x, v), level(&x, c));
            let (lo, hi) = if side > 0.0 {
                (300.0, 3_000.0)
            } else {
                (-3_000.0, -300.0)
            };
            let mut notch = AutoNotch::new(RATE, lo, hi);
            notch.process(&mut x);
            let carrier = db(level(&x, c) / before.1);
            let voice = db(level(&x, v) / before.0);
            assert!(carrier < -30.0, "{side}: carrier {carrier:.1} dB");
            assert!(voice.abs() < 1.0, "{side}: voice {voice:.2} dB");
            let at = notch.notched_hz();
            assert!(at.len() == 1 && (at[0] - c).abs() < 1.0, "{at:?}");
        }
    }

    /// A pitch that moves, as a voice's does, is never notched.
    #[test]
    fn a_moving_pitch_is_left_alone() {
        let mut x = tone(|t| 800.0 + 150.0 * (TAU * 0.7 * t).sin(), |_| 0.01, 4.0);
        let mut notch = AutoNotch::new(RATE, 300.0, 3_000.0);
        let before: f64 = x.iter().map(|z| f64::from(z.norm_sqr())).sum();
        notch.process(&mut x);
        let after: f64 = x.iter().map(|z| f64::from(z.norm_sqr())).sum();
        assert!(notch.notched_hz().is_empty(), "{:?}", notch.notched_hz());
        assert!((10.0 * (after / before).log10()).abs() < 0.1);
    }

    /// A carrier outside the passband is not the notch's.
    #[test]
    fn a_carrier_outside_the_passband_is_not_looked_at() {
        let mut x = tone(|_| -1_200.0, |_| 0.01, 3.0);
        let mut notch = AutoNotch::new(RATE, 300.0, 3_000.0);
        notch.process(&mut x);
        assert!(notch.notched_hz().is_empty());
    }

    /// A carrier that stops is let go of within the spectra it is judged
    /// over.
    #[test]
    fn a_carrier_that_stops_is_let_go() {
        let mut x = tone(|_| 1_500.0, |t| if t < 2.0 { 0.01 } else { 0.0 }, 4.0);
        let mut notch = AutoNotch::new(RATE, 300.0, 3_000.0);
        notch.process(&mut x[..(2.0 * RATE) as usize]);
        assert_eq!(notch.notched_hz().len(), 1);
        notch.process(&mut x[(2.0 * RATE) as usize..]);
        assert!(notch.notched_hz().is_empty());
    }
}
