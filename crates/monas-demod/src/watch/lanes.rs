// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Every watched channel cut out of the band and heard on its own: the
//! sound of each, in AM or narrow FM, at [`LANE_AUDIO_HZ`], whoever is
//! listened to.

use std::sync::Arc;

use monas_dsp::fir::design_lowpass_to_spec;
use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::listen::{Demodulator, Limiter, RateConverter, Sound};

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
    demod: Demodulator,
    rate: RateConverter,
    limiter: Limiter,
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
/// **Then as it is heard**: each lane through the listener's own FM, or AM, its
/// noise reduction, held gain and limiter included, and converted to
/// [`LANE_AUDIO_HZ`]. A lane sounds as its channel did live, but for the
/// noise blanker, which only the listened channel has.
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
    heard: Sound,
    sound: Vec<f32>,
    right: Vec<f32>,
    lanes: Vec<Option<Lane>>,
    /// Blocks taken so far, modulo four: each starts three quarters of a
    /// transform after the last, so a lane's phase stands some quarter
    /// turns on from block to block, and is turned back by them.
    block: usize,
}

impl LaneCutter {
    /// Lanes at `offsets_hz` from the middle of a band running at
    /// `band_rate_hz` (None: a channel the band does not hold), each a
    /// channel `width_hz` wide, heard in AM.
    pub fn new(offsets_hz: &[Option<f64>], band_rate_hz: f64, width_hz: f64) -> Self {
        Self::of(offsets_hz, band_rate_hz, width_hz, Demodulator::am_lane)
    }

    /// The same, heard in narrow FM.
    pub fn fm(offsets_hz: &[Option<f64>], band_rate_hz: f64, width_hz: f64) -> Self {
        Self::of(offsets_hz, band_rate_hz, width_hz, Demodulator::fm_lane)
    }

    fn of(
        offsets_hz: &[Option<f64>],
        band_rate_hz: f64,
        width_hz: f64,
        demod: fn(f64, f64) -> Demodulator,
    ) -> Self {
        let pass = PASS_SHARE * width_hz;
        let stop = STOP_SHARE * width_hz;
        let taps = design_lowpass_to_spec(
            (pass + stop) / 2.0 / band_rate_hz,
            (stop - pass) / band_rate_hz,
            STOPBAND_DB,
        );
        // No slower than holds all the filter lets by.
        let least_hz = LANE_MIN_HZ.max(2.0 * stop);
        let mut down = 1usize;
        while band_rate_hz / (2 * down) as f64 >= least_hz {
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
                    demod: demod(lane_hz, width_hz),
                    limiter: Limiter::new(LANE_AUDIO_HZ),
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
            heard: Sound::default(),
            sound: Vec::new(),
            right: Vec::new(),
            lanes,
            block: 0,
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

    /// The band's noise in a channel's width, power on the band's scale, or
    /// None while it is not known: what each lane's noise reduction takes
    /// for noise, as listening does its channel's.
    pub fn set_noise_power(&mut self, power: Option<f64>) {
        for lane in self.lanes.iter_mut().flatten() {
            lane.demod.set_noise_power(power);
        }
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
                let back = match (3 * lane.bin * self.block) % 4 {
                    0 => Complex::new(1.0, 0.0),
                    1 => Complex::new(0.0, -1.0),
                    2 => Complex::new(-1.0, 0.0),
                    _ => Complex::new(0.0, 1.0),
                };
                self.narrow.iter_mut().for_each(|z| *z *= back);
                lane.demod
                    .process(&self.narrow[self.k / 4..], &mut self.heard);
                lane.rate.process(
                    &self.heard.left,
                    &self.heard.right,
                    &mut self.sound,
                    &mut self.right,
                );
                lane.limiter.process(&mut self.sound, &mut self.right);
                o.extend_from_slice(&self.sound);
            }
            self.block = (self.block + 1) % 4;
            from += self.hop;
        }
        self.held.drain(..from);
    }

    /// A break in the band: every lane starts afresh.
    pub fn reset(&mut self) {
        self.held.clear();
        self.held.resize(self.n / 4, Complex::new(0.0, 0.0));
        self.block = 0;
        for lane in self.lanes.iter_mut().flatten() {
            lane.demod.reset();
            lane.rate.reset();
            lane.limiter.reset();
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
                Complex::from_polar(env as f32, (TAU * (off * t).fract()) as f32)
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
        // A band as good as without noise, and told so.
        c.set_noise_power(Some(1e-9));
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

    /// Seven FM channels 25 kHz apart, each with its own tone at 3 kHz of
    /// deviation: every lane has its own and no other's.
    #[test]
    fn fm_lanes_each_hear_their_own_channel() {
        let rate = 300_000.0;
        let offs: Vec<f64> = (0..7).map(|i| (i as f64 - 3.0) * 25_000.0).collect();
        let tone = |i: usize| 500.0 + 200.0 * i as f64;
        let band: Vec<Complex<f32>> = (0..rate as usize)
            .map(|n| {
                let t = n as f64 / rate;
                offs.iter()
                    .enumerate()
                    .map(|(i, off)| {
                        let swing = 3_000.0 / tone(i) * (TAU * tone(i) * t).sin();
                        Complex::from_polar(0.05, ((TAU * off * t) + swing) as f32)
                    })
                    .sum()
            })
            .collect();
        let held: Vec<Option<f64>> = offs.iter().map(|&o| Some(o)).collect();
        let mut cutter = LaneCutter::fm(&held, rate, 16_000.0);
        let mut out = vec![Vec::new(); 7];
        cutter.push(&band, &mut out);
        for (i, sound) in out.iter().enumerate() {
            let tail = &sound[2_000..];
            let at = |f: f64| {
                tail.iter()
                    .enumerate()
                    .map(|(n, &v)| Complex::from_polar(f64::from(v), -TAU * f * n as f64 / 8_000.0))
                    .sum::<Complex<f64>>()
                    .norm()
            };
            let own = at(tone(i));
            assert!(own / tail.len() as f64 > 0.05, "lane {i} is silent");
            for j in (0..7).filter(|&j| j != i) {
                assert!(at(tone(j)) < own / 50.0, "lane {i} hears {j}");
            }
        }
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
        c.set_noise_power(Some(1e-9));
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

    /// A weak over, 10 dB over the noise, sounds on its lane as it does
    /// listened to: the voice as loud within 1 dB, the pauses as quiet
    /// within 2, where the lane's were 8.5 dB noisier; and nothing on it
    /// passes full scale, where the over's end peaked at 1.16.
    #[test]
    fn an_over_sounds_on_its_lane_as_it_does_live() {
        use crate::listen::{Channel, Deemphasis, Demodulator, ListenMode, Sound};
        let noise = 0.01f64.powi(2) / 10.0;
        // From 2 to 5 s, half a second in two of it voice.
        let iq: Vec<Complex<f32>> = monas_dsp::testkit::Rng::new(7)
            .noise((6.0 * RATE) as usize, noise * RATE / WIDTH)
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let t = i as f64 / RATE;
                if !(2.0..5.0).contains(&t) {
                    return *z;
                }
                let voiced = (t * 2.0).fract() < 0.5;
                let m = if voiced {
                    0.6 * (TAU * 1_000.0 * t).sin()
                } else {
                    0.0
                };
                let turn = TAU * (600_000.0 * t).fract();
                z + Complex::from_polar((0.01 * (1.0 + m)) as f32, turn as f32)
            })
            .collect();
        let mut cutter = LaneCutter::new(&[Some(600_000.0)], RATE, WIDTH);
        let mut out = vec![Vec::new()];
        let mut lane = Vec::new();
        let mut channel = Channel::new(RATE, 600_000.0, ListenMode::Am, WIDTH).unwrap();
        let rate = channel.rate_hz();
        let mut demod = Demodulator::new(ListenMode::Am, rate, WIDTH, Deemphasis::Us50).unwrap();
        let mut down = RateConverter::new(rate, LANE_AUDIO_HZ).unwrap();
        let (mut narrow, mut sound) = (Vec::new(), Sound::default());
        let (mut l, mut r, mut live) = (Vec::new(), Vec::new(), Vec::new());
        for block in iq.chunks(50_000) {
            cutter.set_noise_power(Some(noise));
            cutter.push(block, &mut out);
            lane.extend_from_slice(&out[0]);
            channel.process(block, &mut narrow);
            demod.set_noise_power(Some(noise));
            demod.process(&narrow, &mut sound);
            down.process(&sound.left, &sound.left, &mut l, &mut r);
            live.extend_from_slice(&l);
        }
        let at = |t: f64| (t * LANE_AUDIO_HZ) as usize;
        let pause = |x: &[f32]| {
            let p = [3.3, 3.8, 4.3]
                .iter()
                .map(|&t| rms(&x[at(t)..at(t + 0.15)]).powi(2));
            10.0 * (p.sum::<f64>() / 3.0).log10()
        };
        let voiced = |x: &[f32]| {
            let p = [3.05, 3.55, 4.05]
                .iter()
                .map(|&t| tone(&x[at(t)..at(t + 0.15)], 1_000.0).powi(2));
            10.0 * (p.sum::<f64>() / 3.0).log10()
        };
        let peak = lane.iter().fold(0f32, |p, v| p.max(v.abs()));
        assert!((voiced(&lane) - voiced(&live)).abs() < 1.0);
        let over = pause(&lane) - pause(&live);
        assert!(over < 2.0, "the pauses {over:.1} dB over the live ones");
        assert!(peak < 1.0001, "{peak:.2}");
    }

    /// A lane anywhere in the band runs on from one block to the next: its
    /// bin decides how many quarter turns each block starts after the last,
    /// and a carrier that jumps spreads over the noise, which is then let
    /// through with it: up to 15 dB more of it, on three lanes in four.
    #[test]
    fn the_noise_is_brought_down_alike_on_any_lane() {
        let bin = RATE / LaneCutter::new(&[], RATE, WIDTH).n as f64;
        let noise = 0.05f64.powi(2) / 100.0;
        let left: Vec<f64> = (0..4)
            .map(|k| {
                let off = 600_000.0 + f64::from(k) * bin;
                let mut iq = am(off, 0.0, 0.05, 3.0);
                let n = iq.len();
                let hiss = monas_dsp::testkit::Rng::new(5).noise(n, noise * RATE / WIDTH);
                add(&mut iq, &hiss);
                let mut c = LaneCutter::new(&[Some(off)], RATE, WIDTH);
                c.set_noise_power(Some(noise));
                let (mut out, mut all) = (vec![Vec::new()], Vec::new());
                for block in iq.chunks(50_000) {
                    c.push(block, &mut out);
                    all.extend_from_slice(&out[0]);
                }
                20.0 * rms(settled(&all)).log10()
            })
            .collect();
        assert!(left.iter().all(|l| (l - left[0]).abs() < 1.5), "{left:.1?}");
    }
}
