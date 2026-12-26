// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Sync AM's two sidebands weighed against each other, frequency by
//! frequency: a neighbour heard on one of them is left out, and where
//! neither has one both are heard.
//!
//! **Why it can be told.** Turned onto its carrier, AM's programme lies on
//! the real axis, and a programme that is real has its upper sideband the
//! mirror of its lower: the same power at 1 kHz over the carrier as at
//! 1 kHz under it. A neighbour 5 kHz up spills onto the upper side only, a
//! whistle sits on one side, and so does a station's splatter; noise falls
//! on both alike. So in each bin of the spectrum the side with more power
//! than its mirror carries something the other does not.
//!
//! **How.** The stream is cut into frames of [`FRAME_S`], half
//! overlapping. In each bin each side's power is followed over
//! [`FOLLOW_S`], and the sides are mixed by weights that lean to the
//! quieter one, by the square of how much quieter: as loud as each other
//! they are heard half and half, which is the plain sync AM sound; one 6 dB
//! over the other is heard at a fifth of the mix, one 20 dB over at a
//! hundredth. The sound is the mix, mirrored back into a real signal.

use std::f64::consts::TAU;
use std::sync::Arc;

use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// A frame's length, seconds.
const FRAME_S: f64 = 0.02;
/// How long each side's power is followed over, seconds: long enough that
/// a syllable does not tip the weights, short enough to follow a neighbour
/// starting to talk.
const FOLLOW_S: f64 = 0.15;

/// Weighs the sidebands of a stream turned onto its carrier, sample after
/// sample, and gives the sound out a frame late.
pub struct Sides {
    size: usize,
    hop: usize,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    input: Vec<Complex<f32>>,
    at: usize,
    ready: Vec<f32>,
    sum: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    /// Each side's power, followed, by bin over the carrier.
    upper: Vec<f32>,
    lower: Vec<f32>,
    follow: f32,
    /// The upper side's share of the sound since last asked: its weight,
    /// summed over the power both sides brought, and that power.
    upper_heard: f64,
    heard: f64,
}

impl Sides {
    /// For a stream at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let size = ((FRAME_S * rate_hz).round() as usize)
            .next_power_of_two()
            .max(16);
        let hop = size / 2;
        let mut planner = FftPlanner::new();
        let window = (0..size)
            .map(|i| (0.5 - 0.5 * (TAU * i as f64 / size as f64).cos()).sqrt() as f32)
            .collect();
        let frames_per_s = rate_hz / hop as f64;
        let zero = Complex::new(0.0, 0.0);
        Self {
            size,
            hop,
            forward: planner.plan_fft_forward(size),
            inverse: planner.plan_fft_inverse(size),
            window,
            input: vec![zero; size],
            at: 0,
            ready: vec![0.0; hop],
            sum: vec![0.0; size],
            spectrum: vec![zero; size],
            upper: vec![0.0; size / 2],
            lower: vec![0.0; size / 2],
            follow: (1.0 - (-1.0 / (FOLLOW_S * frames_per_s)).exp()) as f32,
            upper_heard: 0.0,
            heard: 0.0,
        }
    }

    /// How late the sound comes out, samples.
    pub fn latency(&self) -> usize {
        self.size
    }

    /// One sample of the stream, turned onto its carrier and the carrier
    /// taken off; the sound a frame earlier.
    pub fn push(&mut self, z: Complex<f32>) -> f32 {
        let base = self.size - self.hop;
        self.input[base + self.at] = z;
        let out = self.ready[self.at];
        self.at += 1;
        if self.at == self.hop {
            self.at = 0;
            self.frame();
        }
        out
    }

    /// The upper side's share of what was heard since the last call: a
    /// half when both sides were heard alike, toward nothing when the
    /// upper was left out, toward one when the lower was. None before a
    /// frame was heard.
    pub fn take_upper_share(&mut self) -> Option<f64> {
        let share = (self.heard > 0.0).then_some(self.upper_heard / self.heard);
        self.upper_heard = 0.0;
        self.heard = 0.0;
        share
    }

    fn frame(&mut self) {
        let (size, hop) = (self.size, self.hop);
        for ((s, z), w) in self.spectrum.iter_mut().zip(&self.input).zip(&self.window) {
            *s = z * w;
        }
        self.forward.process(&mut self.spectrum);
        // The carrier's bin, and the one half way round, belong to neither
        // side: heard as both give them.
        self.spectrum[0] = Complex::new(self.spectrum[0].re, 0.0);
        self.spectrum[size / 2] = Complex::new(self.spectrum[size / 2].re, 0.0);
        for k in 1..size / 2 {
            let up = self.spectrum[k];
            let down = self.spectrum[size - k].conj();
            let (pu, pl) = (up.norm_sqr(), down.norm_sqr());
            self.upper[k] += self.follow * (pu - self.upper[k]);
            self.lower[k] += self.follow * (pl - self.lower[k]);
            let (u2, l2) = (self.upper[k] * self.upper[k], self.lower[k] * self.lower[k]);
            let w = if u2 + l2 > 0.0 { l2 / (u2 + l2) } else { 0.5 };
            let mix = up * w + down * (1.0 - w);
            // Weighed by what both sides brought: a neighbour left out
            // counts for what it would have been.
            let p = f64::from(pu + pl);
            self.upper_heard += f64::from(w) * p;
            self.heard += p;
            self.spectrum[k] = mix;
            self.spectrum[size - k] = mix.conj();
        }
        self.inverse.process(&mut self.spectrum);
        let scale = 1.0 / size as f32;
        for k in 0..size {
            self.sum[k] += self.spectrum[k].re * scale * self.window[k];
        }
        self.ready.copy_from_slice(&self.sum[..hop]);
        self.sum.copy_within(hop.., 0);
        self.sum[size - hop..].fill(0.0);
        self.input.copy_within(hop.., 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 24_000.0;

    /// A programme of three tones, on both sides alike, as AM turned onto
    /// its carrier gives it: real.
    fn programme(n: usize) -> Vec<Complex<f32>> {
        (0..n)
            .map(|k| {
                let t = k as f64 / RATE;
                let v = 0.2 * (TAU * 400.0 * t).sin()
                    + 0.15 * (TAU * 1_000.0 * t + 1.0).sin()
                    + 0.1 * (TAU * 2_300.0 * t + 2.0).sin();
                Complex::new(v as f32, 0.0)
            })
            .collect()
    }

    /// A neighbour's voice on one side only: noise from 1.5 to 4 kHz over
    /// the carrier (`upper`) or under it.
    fn neighbour(n: usize, power: f64, upper: bool) -> Vec<Complex<f32>> {
        let wide = monas_dsp::testkit::Rng::new(5).noise(n, power * RATE / 2_500.0);
        let mut x = wide;
        let fft = FftPlanner::new().plan_fft_forward(n);
        let ifft = FftPlanner::new().plan_fft_inverse(n);
        fft.process(&mut x);
        for (k, z) in x.iter_mut().enumerate() {
            let f = if k < n / 2 {
                k as f64
            } else {
                k as f64 - n as f64
            } * RATE
                / n as f64;
            let f = if upper { f } else { -f };
            if !(1_500.0..4_000.0).contains(&f) {
                *z = Complex::new(0.0, 0.0);
            }
        }
        ifft.process(&mut x);
        x.iter().map(|z| z / n as f32).collect()
    }

    fn run(x: &[Complex<f32>]) -> (Vec<f32>, usize, Option<f64>) {
        let mut s = Sides::new(RATE);
        let y = x.iter().map(|&z| s.push(z)).collect();
        (y, s.latency(), s.take_upper_share())
    }

    /// What of `y` (late by `late`) is `want`, and what is not, from the
    /// second second on: the gain on `want`, and the rest's power over
    /// `want`'s.
    fn split(y: &[f32], late: usize, want: &[f32]) -> (f64, f64) {
        let from = RATE as usize;
        let (mut along, mut sent, mut all) = (0.0, 0.0, 0.0);
        for n in from..y.len() {
            let (o, w) = (f64::from(y[n]), f64::from(want[n - late]));
            along += o * w;
            sent += w * w;
            all += o * o;
        }
        let gain = along / sent;
        let rest = all - gain * gain * sent;
        (gain, rest / sent)
    }

    fn db(power: f64) -> f64 {
        10.0 * power.log10()
    }

    /// With nothing on either side but the programme, the sound is the
    /// plain sync AM sound, the real part, a frame late.
    #[test]
    fn a_clean_programme_is_heard_as_both_sides_give_it() {
        let x = programme((4.0 * RATE) as usize);
        let want: Vec<f32> = x.iter().map(|z| z.re).collect();
        let (y, late, share) = run(&x);
        let (gain, rest) = split(&y, late, &want);
        assert!((gain - 1.0).abs() < 0.01, "gain {gain}");
        assert!(db(rest) < -40.0, "{:.1} dB", db(rest));
        let share = share.unwrap();
        assert!((share - 0.5).abs() < 0.02, "{share}");
    }

    /// **A neighbour on one side is left out**: as loud as the programme,
    /// on the upper side or the lower, it is heard at least 15 dB under
    /// where the plain sync AM sound has it (21 measured: -24 dB against
    /// -3), and the programme within 1 dB of its level; the share says
    /// which side was heard (0.24 and 0.76).
    #[test]
    fn a_neighbour_on_one_side_is_left_out() {
        let n = (4.0 * RATE) as usize;
        let clean = programme(n);
        let power = clean.iter().map(|z| f64::from(z.norm_sqr())).sum::<f64>() / n as f64;
        let want: Vec<f32> = clean.iter().map(|z| z.re).collect();
        for upper in [true, false] {
            let x: Vec<Complex<f32>> = clean
                .iter()
                .zip(neighbour(n, power, upper))
                .map(|(a, b)| a + b)
                .collect();
            let plain: Vec<f32> = x.iter().map(|z| z.re).collect();
            let (_, before) = split(&plain, 0, &want);
            let (y, late, share) = run(&x);
            let (gain, after) = split(&y, late, &want);
            assert!(
                db(after) < db(before) - 15.0,
                "upper {upper}: {:.1} dB, plainly {:.1} dB",
                db(after),
                db(before)
            );
            assert!(db(gain * gain).abs() < 1.0, "upper {upper}: gain {gain}");
            let share = share.unwrap();
            assert!(
                if upper { share < 0.3 } else { share > 0.7 },
                "upper {upper}: share {share}"
            );
        }
    }

    /// **Noise on both sides is heard as before**: in white noise the
    /// programme stands within 1 dB of where the plain sync AM sound has
    /// it (0.3 dB better, measured), both sides still heard together.
    #[test]
    fn noise_on_both_sides_costs_nothing() {
        let n = (6.0 * RATE) as usize;
        let clean = programme(n);
        let power = clean.iter().map(|z| f64::from(z.norm_sqr())).sum::<f64>() / n as f64;
        let hiss = monas_dsp::testkit::Rng::new(9).noise(n, power);
        let x: Vec<Complex<f32>> = clean.iter().zip(&hiss).map(|(a, b)| a + b).collect();
        let want: Vec<f32> = clean.iter().map(|z| z.re).collect();
        let plain: Vec<f32> = x.iter().map(|z| z.re).collect();
        let (g0, r0) = split(&plain, 0, &want);
        let (y, late, _) = run(&x);
        let (g1, r1) = split(&y, late, &want);
        let (before, after) = (db(g0 * g0 / r0), db(g1 * g1 / r1));
        assert!(
            after > before - 1.0,
            "{after:.1} dB, plainly {before:.1} dB"
        );
    }
}
