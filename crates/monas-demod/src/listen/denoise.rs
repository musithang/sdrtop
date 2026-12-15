// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The noise reduction: the hiss under a voice brought down, the voice
//! left as it was sent.
//!
//! **Where it works.** On the channel's complex samples, before the
//! detector and its gain: there the noise is as steady as the band's, not
//! pumped by an AGC following the voice, so what is noise can be learnt.
//!
//! **How.** The stream is cut into frames of [`FRAME_S`], half overlapping,
//! each turned into its spectrum. In each bin the noise is the least the
//! smoothed spectrum has been over [`MEMORY_S`] (a voice pauses, at least
//! between words, well inside that), scaled up by what the least of noise
//! falls short of its mean, and never more than 6 dB over the bins around
//! it: a carrier is steady too, and is the least of its own bin, but it
//! stands far over its neighbours and is let through. Each bin is then weighed by how far it stands
//! over its noise, the decision-directed way (Ephraim and Malah, 1984):
//! the estimate of the clean bin's share leans on the last frame's, which
//! is what stops a bin of noise flickering in and out as a warble. The
//! gain is Wiener's on that estimate, and a bin let through alone between
//! two held down is held down with them: noise chancing high, where a
//! voice's harmonic spans three bins.
//!
//! **What it is told.** A programme with no pause in it, music on a
//! broadcaster, is never as quiet as its noise in 1.5 s, and its least
//! would pass for the noise: the music itself would be taken down. So the
//! channel's meter, which reads the noise beside the channel where no
//! programme is, is passed in when known, and no bin's noise is taken to
//! stand more than [`TRUSTED`] over it.
//!
//! **Switched off, it goes on listening.** It still learns the noise and
//! still gives the stream out a frame late, only with every bin let
//! through; switching fades from one to the other over [`FADE_S`]. So the
//! switch is heard as the hiss going down or up, not as a frame of the
//! stream dropped or doubled, and switched on again it knows the noise
//! already.
//!
//! **What it never does.** No bin is taken down by more than [`FLOOR_DB`]:
//! the noise is brought down, not cut out, so what is left sounds like a
//! quieter band and not like a voice in a vacuum with birds. A strong
//! signal stands so far over its noise that it passes as it came.

use std::f64::consts::TAU;
use std::sync::Arc;

use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// A frame's length, seconds: a voice's spectrum barely moves inside it.
const FRAME_S: f64 = 0.02;
/// How far back the noise's least is looked for, seconds.
const MEMORY_S: f64 = 1.5;
/// The pieces that span is kept in, so the least can be let go of a piece
/// at a time as it ages.
const PIECES: usize = 6;
/// The bins either side a bin's noise is held to, and how far over their
/// middle it may stand: 6 dB. Noise is about as strong as its neighbours;
/// a carrier is far stronger, and is no noise.
const AROUND: usize = 8;
const NEIGHBOURS: f32 = 4.0;
/// How much a frame's spectrum is smoothed over the last, per frame.
const SMOOTH: f32 = 0.8;
/// How much the clean estimate leans on the last frame's: more, and a
/// voice loses more of its faint harmonics; less, and the noise left
/// warbles.
const LEAN: f32 = 0.95;
/// The most a bin's power is taken to stand over its noise: 60 dB.
const MOST_OVER: f32 = 1e6;
/// The most a bin is taken down, dB.
const FLOOR_DB: f32 = -12.0;
/// How far over the noise the channel's meter reads a bin's noise may be
/// taken to stand, power: 3 dB, the meter's own spread and then some.
const TRUSTED: f32 = 2.0;
/// How long switching on or off fades over, seconds.
const FADE_S: f64 = 0.05;
/// What the least of the smoothed spectrum of noise falls short of its
/// mean by, as measured on noise (the `the_noise_is_learnt_at_its_level`
/// test holds it).
const BIAS: f32 = 2.4;

/// Brings the noise of a complex stream down, block after block.
pub struct Denoiser {
    rate_hz: f64,
    size: usize,
    hop: usize,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// The last frame's samples, the newest last.
    input: Vec<Complex<f32>>,
    /// How far into the hop being taken in, and the hop given out
    /// meanwhile.
    at: usize,
    ready: Vec<Complex<f32>>,
    /// What the frames so far add up to, from the oldest sample not yet
    /// ready.
    sum: Vec<Complex<f32>>,
    spectrum: Vec<Complex<f32>>,
    smoothed: Vec<f32>,
    /// The least of `smoothed` in the piece being filled, and in each
    /// piece before it.
    least_now: Vec<f32>,
    least: Vec<Vec<f32>>,
    /// The least over the pieces before, per bin.
    least_before: Vec<f32>,
    /// The least of each bin over all of it.
    lows: Vec<f32>,
    frames_in_piece: usize,
    per_piece: usize,
    /// The last frame's clean estimate, power, per bin, and each bin's
    /// gain.
    clean: Vec<f32>,
    gain: Vec<f32>,
    floor: f32,
    frames: usize,
    /// The noise the channel's meter reads, per bin of the spectrum, when
    /// known.
    known: Option<f32>,
    /// Whether it is switched on; how far its gains are heard, from
    /// nothing to whole; and how far that moves a frame.
    on: bool,
    heard: f32,
    fade: f32,
}

impl Denoiser {
    /// For a stream at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let size = ((FRAME_S * rate_hz).round() as usize)
            .next_power_of_two()
            .max(16);
        let hop = size / 2;
        let mut planner = FftPlanner::new();
        // The square root of a Hann window, on the way in and on the way
        // out: its halves overlapping add to one.
        let window = (0..size)
            .map(|i| (0.5 - 0.5 * (TAU * i as f64 / size as f64).cos()).sqrt() as f32)
            .collect();
        let frames_per_s = rate_hz / hop as f64;
        let zero = Complex::new(0.0, 0.0);
        Self {
            rate_hz,
            size,
            hop,
            forward: planner.plan_fft_forward(size),
            inverse: planner.plan_fft_inverse(size),
            window,
            input: vec![zero; size],
            at: 0,
            ready: vec![zero; hop],
            sum: vec![zero; size],
            spectrum: vec![zero; size],
            smoothed: vec![0.0; size],
            least_now: vec![f32::INFINITY; size],
            least: Vec::with_capacity(PIECES),
            least_before: vec![f32::INFINITY; size],
            lows: vec![0.0; size],
            frames_in_piece: 0,
            per_piece: ((MEMORY_S * frames_per_s / PIECES as f64).round() as usize).max(1),
            clean: vec![0.0; size],
            gain: vec![0.0; size],
            floor: 10f32.powf(FLOOR_DB / 20.0),
            frames: 0,
            known: None,
            on: true,
            heard: 1.0,
            fade: (1.0 / (FADE_S * frames_per_s)).min(1.0) as f32,
        }
    }

    /// The noise in the channel, power over `bandwidth_hz` on the stream's
    /// scale (the channel meter's `noise_dbfs`), or None while it is not
    /// known: no bin's noise is taken to stand over it by more than
    /// [`TRUSTED`].
    pub fn set_noise_power(&mut self, power: Option<f64>, bandwidth_hz: f64) {
        // White at that density over the whole rate, one bin of the
        // windowed spectrum holds the window's energy times it: half the
        // frame, for a Hann's square root.
        self.known = power
            .filter(|p| p.is_finite() && *p > 0.0 && bandwidth_hz > 0.0)
            .map(|p| (p * self.rate_hz / bandwidth_hz * self.size as f64 / 2.0) as f32);
    }

    /// Switch it on or off: off, every bin is let through, the noise still
    /// learnt and the stream still a frame late.
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    /// Whether it is switched on.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// How late it gives the stream out, samples.
    #[cfg(test)]
    fn latency(&self) -> usize {
        self.size
    }

    /// Bring the noise in `x` down, in place; what comes out is a frame
    /// late.
    pub fn process(&mut self, x: &mut [Complex<f32>]) {
        let base = self.size - self.hop;
        for z in x.iter_mut() {
            self.input[base + self.at] = *z;
            *z = self.ready[self.at];
            self.at += 1;
            if self.at == self.hop {
                self.at = 0;
                self.frame();
            }
        }
    }

    /// One frame: its spectrum weighed, added onto what is given out.
    fn frame(&mut self) {
        let (size, hop) = (self.size, self.hop);
        for ((s, z), w) in self.spectrum.iter_mut().zip(&self.input).zip(&self.window) {
            *s = z * w;
        }
        self.forward.process(&mut self.spectrum);
        self.frames += 1;
        let first = self.frames == 1;
        for k in 0..size {
            let p = self.spectrum[k].norm_sqr();
            let s = &mut self.smoothed[k];
            *s = if first {
                p
            } else {
                SMOOTH * *s + (1.0 - SMOOTH) * p
            };
            self.least_now[k] = self.least_now[k].min(*s);
        }
        self.frames_in_piece += 1;
        if self.frames_in_piece == self.per_piece {
            if self.least.len() == PIECES {
                self.least.remove(0);
            }
            self.least.push(std::mem::replace(
                &mut self.least_now,
                vec![f32::INFINITY; size],
            ));
            self.frames_in_piece = 0;
            for (k, least) in self.least_before.iter_mut().enumerate() {
                let pieces = self.least.iter().map(|piece| piece[k]);
                *least = pieces.fold(f32::INFINITY, f32::min);
            }
        }
        for ((low, now), before) in self
            .lows
            .iter_mut()
            .zip(&self.least_now)
            .zip(&self.least_before)
        {
            *low = now.min(*before);
        }
        // The bins around each, in order of size: from one bin to the next
        // one leaves and one comes in.
        let mut around: [f32; 2 * AROUND + 1] = [0.0; 2 * AROUND + 1];
        for (j, a) in around.iter_mut().enumerate() {
            *a = self.lows[(size + j - AROUND) % size];
        }
        around.sort_unstable_by(f32::total_cmp);
        for k in 0..size {
            if k > 0 {
                let gone = self.lows[(k + size - 1 - AROUND) % size];
                let come = self.lows[(k + AROUND) % size];
                replace_sorted(&mut around, gone, come);
            }
            // A steady carrier is the least of its own bin: no bin's noise
            // stands more than NEIGHBOURS over its neighbours' middle.
            let least = self.lows[k].min(NEIGHBOURS * around[AROUND]);
            let noise = self
                .known
                .map_or(BIAS * least, |known| (BIAS * least).min(TRUSTED * known))
                .max(f32::MIN_POSITIVE);
            let p = self.spectrum[k].norm_sqr();
            // Over digital silence the noise is nothing; held to a million
            // the shares stay numbers.
            let over = (p / noise).min(MOST_OVER);
            let share = (LEAN * self.clean[k] / noise).min(MOST_OVER)
                + (1.0 - LEAN) * (over - 1.0).max(0.0);
            let gain = (share / (1.0 + share)).max(self.floor);
            self.clean[k] = gain * gain * p;
            self.gain[k] = gain;
        }
        let target = if self.on { 1.0 } else { 0.0 };
        self.heard += (target - self.heard).clamp(-self.fade, self.fade);
        // A bin let through alone, its neighbours held down, is noise that
        // chanced high, and heard as a warble; a voice's harmonic spreads
        // over three bins of the window and keeps its gain.
        for k in 0..size {
            let (a, b, c) = (
                self.gain[(k + size - 1) % size],
                self.gain[k],
                self.gain[(k + 1) % size],
            );
            let middle = a.max(b).min(a.min(b).max(c));
            let gain = 1.0 + self.heard * (middle - 1.0);
            self.spectrum[k] *= gain / size as f32;
        }
        self.inverse.process(&mut self.spectrum);
        for k in 0..size {
            self.sum[k] += self.spectrum[k] * self.window[k];
        }
        // Its first half now has both frames over it: ready.
        self.ready.copy_from_slice(&self.sum[..hop]);
        self.sum.copy_within(hop.., 0);
        self.sum[size - hop..].fill(Complex::new(0.0, 0.0));
        self.input.copy_within(hop.., 0);
    }

    /// Forget the stream so far, the noise learnt with it.
    pub fn reset(&mut self) {
        let (known, on) = (self.known, self.on);
        *self = Self::new(self.rate_hz);
        self.known = known;
        self.on = on;
        self.heard = if on { 1.0 } else { 0.0 };
    }
}

/// `gone` out of `sorted` and `come` in, kept in order.
fn replace_sorted(sorted: &mut [f32], gone: f32, come: f32) {
    let mut at = sorted.iter().position(|v| *v >= gone).unwrap_or(0);
    while at + 1 < sorted.len() && sorted[at + 1] < come {
        sorted[at] = sorted[at + 1];
        at += 1;
    }
    while at > 0 && sorted[at - 1] > come {
        sorted[at] = sorted[at - 1];
        at -= 1;
    }
    sorted[at] = come;
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 12_000.0;

    fn noise(secs: f64, power: f64, seed: u64) -> Vec<Complex<f32>> {
        monas_dsp::testkit::Rng::new(seed).noise((secs * RATE) as usize, power)
    }

    /// A voice: harmonics of a 140 Hz pitch up to 2.6 kHz, a syllable's
    /// worth on, a pause off, at `amplitude` while on.
    fn voice(secs: f64, amplitude: f64) -> Vec<Complex<f32>> {
        (0..(secs * RATE) as usize)
            .map(|n| {
                let t = n as f64 / RATE;
                let on = (t % 0.6) < 0.35;
                if !on {
                    return Complex::new(0.0, 0.0);
                }
                let pitch = 140.0 + 15.0 * (TAU * 1.3 * t).sin();
                let z: Complex<f64> = (1..=18)
                    .map(|h| {
                        let a = amplitude / h as f64;
                        Complex::from_polar(a, TAU * pitch * h as f64 * t - 1_300.0 * TAU * t)
                    })
                    .sum();
                Complex::new(z.re as f32, z.im as f32)
            })
            .collect()
    }

    fn add(a: &[Complex<f32>], b: &[Complex<f32>]) -> Vec<Complex<f32>> {
        a.iter().zip(b).map(|(x, y)| x + y).collect()
    }

    fn power(x: &[Complex<f32>]) -> f64 {
        x.iter().map(|z| f64::from(z.norm_sqr())).sum::<f64>() / x.len() as f64
    }

    fn run(x: &[Complex<f32>]) -> (Vec<Complex<f32>>, usize) {
        let mut d = Denoiser::new(RATE);
        let mut y = x.to_vec();
        d.process(&mut y);
        (y, d.latency())
    }

    /// Noise alone comes out at the floor: 12 dB down, give or take one,
    /// once it has been learnt.
    #[test]
    fn the_noise_is_learnt_at_its_level() {
        let x = noise(6.0, 1e-4, 3);
        let (y, _) = run(&x);
        let tail = |v: &[Complex<f32>]| power(&v[v.len() / 2..]);
        let down = 10.0 * (tail(&y) / tail(&x)).log10();
        assert!((down - f64::from(FLOOR_DB)).abs() < 1.0, "{down:.2} dB");
    }

    /// **What noise is left does not warble**: a bin flaring 8 dB over
    /// its frame's mean, which noise does by chance (e^-6.3 of bins), is
    /// no more common in what comes out than in what went in.
    #[test]
    fn what_noise_is_left_does_not_warble() {
        let x = noise(8.0, 1e-4, 6);
        let (y, _) = run(&x);
        let flares = |v: &[Complex<f32>]| {
            let fft = FftPlanner::new().plan_fft_forward(256);
            let (mut over, mut all) = (0usize, 0usize);
            for frame in v[v.len() / 2..].as_chunks::<256>().0 {
                let mut f = frame.to_vec();
                fft.process(&mut f);
                let p: Vec<f32> = f.iter().map(|z| z.norm_sqr()).collect();
                let mean = p.iter().sum::<f32>() / p.len() as f32;
                over += p.iter().filter(|&&q| q > 6.3 * mean).count();
                all += p.len();
            }
            over as f64 / all as f64
        };
        let (went, came) = (flares(&x), flares(&y));
        assert!(
            came < 1.5 * went,
            "flares {came:.4} out against {went:.4} in"
        );
    }

    /// **A carrier is not noise**: AM's carrier, steady for as long as it
    /// is heard, comes through at its level and its sidebands with it.
    #[test]
    fn a_steady_carrier_is_let_through() {
        let x: Vec<Complex<f32>> = add(
            &(0..(4.0 * RATE) as usize)
                .map(|n| {
                    let t = n as f64 / RATE;
                    let m = 1.0 + 0.5 * (TAU * 700.0 * t).sin();
                    Complex::from_polar((0.05 * m) as f32, (TAU * 120.0 * t) as f32)
                })
                .collect::<Vec<_>>(),
            &noise(4.0, 1e-7, 7),
        );
        let (y, late) = run(&x);
        let from = x.len() / 2;
        let error: Vec<Complex<f32>> = (from..x.len()).map(|n| y[n] - x[n - late]).collect();
        let off = 10.0 * (power(&error) / power(&x[from - late..x.len() - late])).log10();
        assert!(off < -25.0, "{off:.1} dB");
    }

    /// Out of digital silence a tone comes through whole, from its first
    /// frames on.
    #[test]
    fn a_tone_out_of_silence_is_whole() {
        let x: Vec<Complex<f32>> = (0..(2.0 * RATE) as usize)
            .map(|n| {
                let t = n as f64 / RATE;
                let a = if t < 1.0 { 0.0 } else { 0.1 };
                Complex::from_polar(a, (TAU * 900.0 * t) as f32)
            })
            .collect();
        let (y, late) = run(&x);
        for n in (1.05 * RATE) as usize..x.len() {
            assert!(
                (y[n] - x[n - late]).norm() < 1e-3,
                "{n}: {} {}",
                y[n],
                x[n - late]
            );
        }
    }

    /// With the noise off, the stream comes back as it went in, late.
    #[test]
    fn a_strong_signal_passes_as_it_came() {
        let x = add(&voice(4.0, 0.05), &noise(4.0, 1e-9, 4));
        let (y, late) = run(&x);
        let from = x.len() / 2;
        let error: Vec<Complex<f32>> = (from..x.len()).map(|n| y[n] - x[n - late]).collect();
        let off = 10.0 * (power(&error) / power(&x[from - late..x.len() - late])).log10();
        assert!(off < -30.0, "{off:.1} dB");
    }

    /// **A voice in noise comes out cleaner**: at 10 dB over the noise in
    /// its passband, the pauses come out at least 9 dB quieter (12
    /// measured) while the voice in the syllables loses under 2 dB (1.7
    /// measured, most of it from its faintest harmonics, and the AGC after
    /// gives the level back).
    #[test]
    fn a_voice_in_noise_comes_out_cleaner() {
        let secs = 6.0;
        let clean = voice(secs, 0.01);
        let on_power = {
            let on: Vec<Complex<f32>> = clean.iter().copied().filter(|z| z.norm() > 0.0).collect();
            power(&on)
        };
        let hiss = noise(secs, on_power / 10.0 * RATE / 2_700.0, 5);
        let x = add(&clean, &hiss);
        let (y, late) = run(&x);
        // Judge the last three seconds: the pauses' noise, and how much of
        // the voice itself is in the syllables, by projecting what came out
        // on what was sent.
        let mut off = (Vec::new(), Vec::new());
        let (mut along, mut sent) = (Complex::new(0.0f64, 0.0), 0.0f64);
        for n in (3.0 * RATE) as usize..x.len() {
            let t = (n - late) as f64 / RATE % 0.6;
            let c = clean[n - late];
            let c = Complex::new(f64::from(c.re), f64::from(c.im));
            let o = Complex::new(f64::from(y[n].re), f64::from(y[n].im));
            if (0.05..0.30).contains(&t) {
                along += o * c.conj();
                sent += c.norm_sqr();
            } else if (0.40..0.55).contains(&t) {
                off.0.push(x[n - late]);
                off.1.push(y[n]);
            }
        }
        let pause = 10.0 * (power(&off.1) / power(&off.0)).log10();
        let syllable = 20.0 * (along.norm() / sent).log10();
        assert!(pause < -9.0, "pauses only {pause:.1} dB down");
        assert!(syllable > -2.0, "the voice {syllable:.1} dB down");
    }
    /// **Music is no noise**: a broadcaster's programme with no pause in it,
    /// 40 dB over the band's noise, loses under 0.5 dB of itself once the
    /// channel's noise is known (0.1 measured). Its least over 1.5 s alone
    /// passed for the noise, and the programme lost 7.8 dB.
    #[test]
    fn music_with_no_pause_is_let_through() {
        let rate = 24_000.0;
        let n = (8.0 * rate) as usize;
        let mut rng = monas_dsp::testkit::Rng::new(11);
        // Sixty tones under 5 kHz, each swelling and fading slowly.
        let tones: Vec<(f64, f64, f64)> = (0..60)
            .map(|_| {
                (
                    60.0 + 4_900.0 * rng.unit(),
                    TAU * rng.unit(),
                    0.2 + 2.0 * rng.unit(),
                )
            })
            .collect();
        let clean: Vec<Complex<f32>> = (0..n)
            .map(|k| {
                let t = k as f64 / rate;
                let m: f64 = tones
                    .iter()
                    .map(|&(f, phase, swell)| {
                        (0.6 + 0.4 * (TAU * swell * t + phase).sin()) * (TAU * f * t + phase).sin()
                    })
                    .sum::<f64>()
                    * 0.3
                    / 60f64.sqrt();
                Complex::new((0.05 * (1.0 + m)) as f32, 0.0)
            })
            .collect();
        let width = 10_000.0;
        let band = power(&clean) * 1e-4 * rate / width;
        let x = add(&clean, &monas_dsp::testkit::Rng::new(13).noise(n, band));
        let programme = |known: bool| {
            let mut d = Denoiser::new(rate);
            if known {
                d.set_noise_power(Some(band * width / rate), width);
            }
            let mut y = x.clone();
            d.process(&mut y);
            let late = d.latency();
            // How much of the programme is in what came out: what came out
            // projected on what was sent, the carrier aside.
            let carrier = Complex::new(0.05f64, 0.0);
            let (mut along, mut sent) = (Complex::new(0.0f64, 0.0), 0.0f64);
            for k in n / 2..n {
                let c = clean[k - late];
                let c = Complex::new(f64::from(c.re), f64::from(c.im)) - carrier;
                let o = Complex::new(f64::from(y[k].re), f64::from(y[k].im)) - carrier;
                along += o * c.conj();
                sent += c.norm_sqr();
            }
            20.0 * (along.norm() / sent).log10()
        };
        let (guessed, told) = (programme(false), programme(true));
        assert!(told > -0.5, "{told:.2} dB, {guessed:.2} dB untold");
    }

    /// **Switching is heard as the hiss moving, nothing else**: noise
    /// alone, the noise reduction switched off at 3 s and on again at 5 s.
    /// Off, the stream comes out as it went in, to the FFT's rounding, a
    /// frame late, as late as it was on: nothing dropped or doubled. No 5 ms of the
    /// switches is quieter than the noise brought down nor louder than the
    /// noise itself, so there is no gap and no burst. And switched on again
    /// it is back at its 12 dB within 0.1 s, the noise not learnt anew.
    #[test]
    fn switching_is_heard_as_the_hiss_moving_nothing_else() {
        let x = noise(7.0, 1e-4, 12);
        let mut d = Denoiser::new(RATE);
        let late = d.latency();
        let mut y = Vec::with_capacity(x.len());
        for (i, block) in x.chunks(240).enumerate() {
            let t = (i * 240) as f64 / RATE;
            if (t - 3.0).abs() < 1e-9 {
                d.set_on(false);
            } else if (t - 5.0).abs() < 1e-9 {
                d.set_on(true);
            }
            let mut b = block.to_vec();
            d.process(&mut b);
            y.extend(b);
        }
        let at = |s: f64| (s * RATE) as usize;
        let error: Vec<Complex<f32>> = (at(3.5)..at(5.0)).map(|n| y[n] - x[n - late]).collect();
        let off = 10.0 * (power(&error) / 1e-4).log10();
        assert!(off < -60.0, "off, {off:.1} dB from the stream");
        let level = |a: usize, b: usize| 10.0 * (power(&y[a..b]) / 1e-4).log10();
        let window = at(0.005);
        for switch in [3.0, 5.0] {
            for n in (at(switch - 0.05)..at(switch + 0.2)).step_by(window) {
                let l = level(n, n + window);
                assert!(
                    (f64::from(FLOOR_DB) - 3.0..3.0).contains(&l),
                    "{l:.1} dB at {:.3} s",
                    n as f64 / RATE
                );
            }
        }
        let again = level(at(5.1), at(5.6));
        assert!(
            (again - f64::from(FLOOR_DB)).abs() < 1.5,
            "{again:.1} dB once on again"
        );
    }
}
