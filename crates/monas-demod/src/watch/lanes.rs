// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Every watched channel cut out of the band and heard on its own: the
//! sound of each, in AM, at [`LANE_AUDIO_HZ`], whoever is listened to.

use std::sync::Arc;

use monas_dsp::fir::design_lowpass_to_spec;
use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::listen::{Am, RateConverter};

/// The rate each lane's sound comes out at, Hz.
pub const LANE_AUDIO_HZ: f64 = 8_000.0;
/// The least rate a lane is cut to before its sound is made, Hz: room for
/// the channel and the slope of its filter.
const LANE_MIN_HZ: f64 = 16_000.0;
/// The fewest bins a lane takes from the band's spectrum.
const MIN_BINS: usize = 64;
/// How deep the lane's filter stops its neighbours, dB.
const STOPBAND_DB: f64 = 70.0;
/// The filter's passband edge and stopband edge, as shares of the channel's
/// width: 3 and 5.5 kHz on a 5 kHz channel, short of the next 8.33 kHz
/// channel's own edge.
const PASS_SHARE: f64 = 0.6;
const STOP_SHARE: f64 = 1.1;

/// One lane: its place in the band's spectrum and what turns it to sound.
struct Lane {
    bin: usize,
    am: Am,
    rate: RateConverter,
}

/// Cuts each channel of a band to its own sound.
///
/// **One spectrum of the band, every lane from it** (overlap-save): the band
/// is taken a block of `n` at a time, each overlapping the last by a
/// quarter, and transformed once. A lane is the `k` bins about its channel,
/// weighted by the channel's filter and transformed back: the channel
/// filtered and brought down to `n / k` times slower in one step, the
/// block's first quarter, which the overlap fed, dropped. The cost is one
/// transform of the band however many lanes there are, and a small one a
/// lane, never a mixer a lane at the band's rate.
///
/// **Then as AM is heard**: each lane's envelope, its carrier taken out and
/// its level brought to full scale, as the listener's AM does, then
/// converted to [`LANE_AUDIO_HZ`]. A lane sounds as its channel did live.
pub struct LaneCutter {
    n: usize,
    k: usize,
    hop: usize,
    forward: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
    /// The filter at the lane's `k` bins, in transform order.
    filter: Vec<Complex<f32>>,
    held: Vec<Complex<f32>>,
    spectrum: Vec<Complex<f32>>,
    narrow: Vec<Complex<f32>>,
    envelope: Vec<f32>,
    sound: Vec<f32>,
    right: Vec<f32>,
    lanes: Vec<Option<Lane>>,
    lane_hz: f64,
}

impl LaneCutter {
    /// Lanes at `offsets_hz` from the middle of a band running at
    /// `band_rate_hz` (None: a channel the band does not hold), each a
    /// channel `width_hz` wide.
    pub fn new(offsets_hz: &[Option<f64>], band_rate_hz: f64, width_hz: f64) -> Self {
        let pass = PASS_SHARE * width_hz;
        let stop = STOP_SHARE * width_hz;
        let taps = design_lowpass_to_spec(
            (pass + stop) / 2.0 / band_rate_hz,
            (stop - pass) / band_rate_hz,
            STOPBAND_DB,
        );
        let mut down = 1usize;
        while band_rate_hz / (2 * down) as f64 >= LANE_MIN_HZ {
            down *= 2;
        }
        let mut k = MIN_BINS;
        while k * down / 4 < taps.len() {
            k *= 2;
        }
        let n = k * down;
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(n);
        let back = planner.plan_fft_inverse(k);
        let mut h: Vec<Complex<f32>> = taps.iter().map(|&t| Complex::new(t, 0.0)).collect();
        h.resize(n, Complex::new(0.0, 0.0));
        forward.process(&mut h);
        let scale = 1.0 / n as f32;
        let filter = (0..k).map(|j| h[Self::bin_of(j, k, n)] * scale).collect();
        let lane_hz = band_rate_hz / down as f64;
        let lanes = offsets_hz
            .iter()
            .map(|off| {
                off.map(|off| Lane {
                    bin: (off / band_rate_hz * n as f64).round().rem_euclid(n as f64) as usize,
                    am: Am::envelope(lane_hz),
                    rate: RateConverter::new(lane_hz, LANE_AUDIO_HZ)
                        .expect("a lane's rate and the sound's are both positive"),
                })
            })
            .collect();
        Self {
            n,
            k,
            hop: n - n / 4,
            forward,
            back,
            filter,
            held: vec![Complex::new(0.0, 0.0); n / 4],
            spectrum: Vec::with_capacity(n),
            narrow: Vec::with_capacity(k),
            envelope: Vec::new(),
            sound: Vec::new(),
            right: Vec::new(),
            lanes,
            lane_hz,
        }
    }

    /// The band's bin a lane's `j`-th bin is, about the lane's own: the
    /// first half above it, the second below, as a transform orders them.
    fn bin_of(j: usize, k: usize, n: usize) -> usize {
        if j < k / 2 {
            j
        } else {
            n - k + j
        }
    }

    /// The rate a lane is cut to before its sound is made, Hz.
    pub fn lane_rate_hz(&self) -> f64 {
        self.lane_hz
    }

    /// The next block of the band; each lane's sound since the last, in
    /// `out` (one vector a lane, empty for a lane outside the band).
    pub fn push(&mut self, band_iq: &[Complex<f32>], out: &mut [Vec<f32>]) {
        for o in out.iter_mut() {
            o.clear();
        }
        self.held.extend_from_slice(band_iq);
        let mut from = 0;
        while self.held.len() - from >= self.n {
            self.spectrum.clear();
            self.spectrum
                .extend_from_slice(&self.held[from..from + self.n]);
            self.forward.process(&mut self.spectrum);
            for (lane, o) in self.lanes.iter_mut().zip(out.iter_mut()) {
                let Some(lane) = lane else {
                    continue;
                };
                self.narrow.clear();
                self.narrow.extend((0..self.k).map(|j| {
                    let b = (lane.bin + Self::bin_of(j, self.k, self.n)) % self.n;
                    self.spectrum[b] * self.filter[j]
                }));
                self.back.process(&mut self.narrow);
                self.envelope.clear();
                self.envelope.extend(
                    self.narrow[self.k / 4..]
                        .iter()
                        .map(|&z| lane.am.sample(z) as f32),
                );
                lane.rate.process(
                    &self.envelope,
                    &self.envelope,
                    &mut self.sound,
                    &mut self.right,
                );
                o.extend_from_slice(&self.sound);
            }
            from += self.hop;
        }
        self.held.drain(..from);
    }

    /// A break in the band: every lane starts afresh.
    pub fn reset(&mut self) {
        self.held.clear();
        self.held.resize(self.n / 4, Complex::new(0.0, 0.0));
        for lane in self.lanes.iter_mut().flatten() {
            lane.am = Am::envelope(self.lane_hz);
            lane.rate.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f64 = 2_400_000.0;
    const WIDTH: f64 = 5_000.0;

    /// A carrier at `off` Hz, `depth` AM at 1 kHz, amplitude `a`.
    fn am(off: f64, depth: f64, a: f64, secs: f64) -> Vec<Complex<f32>> {
        (0..(secs * RATE) as usize)
            .map(|i| {
                let t = i as f64 / RATE;
                let env = a * (1.0 + depth * (TAU * 1_000.0 * t).cos());
                Complex::from_polar(env as f32, (TAU * off * t) as f32)
            })
            .collect()
    }

    fn add(a: &mut [Complex<f32>], b: &[Complex<f32>]) {
        for (x, y) in a.iter_mut().zip(b) {
            *x += *y;
        }
    }

    /// The amplitude of `hz` in `x`, sampled at [`LANE_AUDIO_HZ`].
    fn tone(x: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let p = TAU * hz * i as f64 / LANE_AUDIO_HZ;
            re += v as f64 * p.cos();
            im += v as f64 * p.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    fn cut(offsets: &[Option<f64>], iq: &[Complex<f32>], chunk: usize) -> Vec<Vec<f32>> {
        let mut c = LaneCutter::new(offsets, RATE, WIDTH);
        let mut all = vec![Vec::new(); offsets.len()];
        let mut out = vec![Vec::new(); offsets.len()];
        for block in iq.chunks(chunk) {
            c.push(block, &mut out);
            for (a, o) in all.iter_mut().zip(&out) {
                a.extend_from_slice(o);
            }
        }
        all
    }

    /// The last second, once every filter has settled.
    fn settled(x: &[f32]) -> &[f32] {
        let n = LANE_AUDIO_HZ as usize;
        assert!(x.len() > n + n / 2, "only {} samples", x.len());
        &x[x.len() - n..]
    }

    #[test]
    fn an_am_tone_on_a_lane_comes_out_as_audio() {
        let iq = am(600_000.0, 0.8, 0.05, 2.0);
        let out = cut(&[Some(600_000.0)], &iq, 50_000);
        let a = settled(&out[0]);
        let at_1k = tone(a, 1_000.0);
        assert!((0.8 * 0.891..=0.8 * 1.122).contains(&at_1k), "{at_1k}");
        assert!(tone(a, 2_000.0) < at_1k / 30.0);
        // Two seconds of band, two seconds of sound, give or take the
        // filters' fill.
        let secs = out[0].len() as f64 / LANE_AUDIO_HZ;
        assert!((1.9..=2.0).contains(&secs), "{secs}");
    }

    #[test]
    fn the_neighbour_eight_khz_away_is_kept_out() {
        let mut iq = am(600_000.0, 0.0, 0.05, 2.0);
        add(&mut iq, &am(608_333.0, 0.8, 0.05, 2.0));
        let out = cut(&[Some(600_000.0)], &iq, 50_000);
        let leak = rms(settled(&out[0]));
        assert!(leak <= 0.8 * 10f64.powf(-50.0 / 20.0), "{leak}");
    }

    #[test]
    fn a_lane_outside_the_band_stays_empty() {
        let iq = am(600_000.0, 0.8, 0.05, 0.5);
        let out = cut(&[None, Some(600_000.0)], &iq, 50_000);
        assert!(out[0].is_empty());
        assert!(!out[1].is_empty());
    }

    #[test]
    fn blocks_of_any_size_give_the_same_audio() {
        let iq = am(-300_000.0, 0.5, 0.05, 1.0);
        let whole = cut(&[Some(-300_000.0)], &iq, iq.len());
        let pieces = cut(&[Some(-300_000.0)], &iq, 37_123);
        assert!(!whole[0].is_empty());
        assert_eq!(whole, pieces);
    }

    /// What ten lanes cost at 10 MS/s, printed: run by hand with
    /// `--ignored --nocapture` on the machine in question.
    #[test]
    #[ignore]
    fn lanes_cost_at_ten_megasamples() {
        let rate = 10_000_000.0;
        let offsets: Vec<Option<f64>> = (0..10).map(|i| Some(-3.6e6 + i as f64 * 0.8e6)).collect();
        let iq: Vec<Complex<f32>> = (0..rate as usize)
            .map(|i| Complex::from_polar(0.05, (TAU * 1.1e6 * i as f64 / rate) as f32))
            .collect();
        let mut c = LaneCutter::new(&offsets, rate, WIDTH);
        let mut out = vec![Vec::new(); offsets.len()];
        c.push(&iq[..100_000], &mut out);
        let t = std::time::Instant::now();
        for block in iq.chunks(131_072) {
            c.push(block, &mut out);
        }
        let us = t.elapsed().as_micros();
        println!(
            "ten lanes at 10 MS/s: {us} us for one second of band ({:.1} % of a core)",
            us as f64 / 1e4
        );
    }

    #[test]
    fn a_reset_starts_clean() {
        let a = am(600_000.0, 0.8, 0.2, 0.5);
        let b = am(600_000.0, 0.3, 0.01, 1.0);
        let mut c = LaneCutter::new(&[Some(600_000.0)], RATE, WIDTH);
        let mut out = vec![Vec::new()];
        c.push(&a, &mut out);
        c.reset();
        let mut after = Vec::new();
        for block in b.chunks(50_000) {
            c.push(block, &mut out);
            after.extend_from_slice(&out[0]);
        }
        assert_eq!(after, cut(&[Some(600_000.0)], &b, 50_000)[0]);
    }
}
