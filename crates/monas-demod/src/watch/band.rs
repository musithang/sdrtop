// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The band, cut out of the radio's stream, and every channel's level in it.
//!
//! **One spectrum, every channel.** The band is mixed to the middle and
//! slowed in two stages to about [`BAND_RATE_HZ`], then averaged spectra of
//! it give each channel its power and the band its floor. A channel's level
//! is its power over that floor in the channel's width, measured as the
//! listening meter measures one channel, so the two agree.
//!
//! **The floor is the band's quiet bins**, a low quantile of them: a busy
//! band, most of its channels talking, still has its noise between them,
//! where a mean would rise with the traffic.

use std::sync::Arc;

use monas_dsp::fir::{design_lowpass_to_spec, StreamingDecimator};
use monas_dsp::nco::Nco;
use num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// The rate the band is slowed to, about: each stage divides by a whole
/// number, so the rate a radio's stream gives is this or a little over.
pub const BAND_RATE_HZ: f64 = 250_000.0;
/// The share of the radio's span a channel must sit inside, as the
/// listening channel's.
const USABLE_SPAN: f64 = 0.8;
/// The size of one spectrum of the band.
const BINS: usize = 256;
/// How often a level comes out, seconds.
const LEVEL_EVERY_S: f64 = 0.1;
/// The quantile of the band's bins taken as its floor.
const FLOOR_QUANTILE: f64 = 0.2;
/// That quantile of a standard normal, for the Gamma correction.
const FLOOR_QUANTILE_Z: f64 = -0.841_621_233_572_914_3;
/// The stopband of either stage, dB.
const STOPBAND_DB: f64 = 70.0;
/// The last stage's factor, when the stream is fast enough for two.
const LAST_FACTOR: usize = 4;
/// The nearest a band's edge may sit to the radio's DC, Hz.
const DC_CLEARANCE_HZ: f64 = 100_000.0;
/// How far below the band the radio sits when it can, Hz.
const BELOW_HZ: f64 = 400_000.0;

/// A band of channels, all the same width.
#[derive(Clone, Debug, PartialEq)]
pub struct BandSpec {
    pub lo_hz: f64,
    pub hi_hz: f64,
    pub channels_hz: Vec<f64>,
    pub channel_width_hz: f64,
}

/// What is on one channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelPower {
    /// Everything inside the channel, dB under full scale.
    pub dbfs: f64,
    /// What is on it over the band's floor, dB.
    pub snr_db: f64,
}

/// One averaged spectrum's account of the band.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    /// Each channel, in the band's order; None where the radio's span does
    /// not hold it.
    pub channels: Vec<Option<ChannelPower>>,
    /// The band from its low edge to its high, a value per bin, dB under
    /// full scale.
    pub spectrum_dbfs: Vec<f32>,
    /// The power one channel's width holds with nothing on it, dB under
    /// full scale.
    pub floor_dbfs: f64,
}

/// The radio's centre that holds the band inside the usable span with its
/// nearest edge clear of DC: [`BELOW_HZ`] under the band where the span has
/// room, less where it has not, and on the band's middle when a span is too
/// narrow to keep DC out at all.
pub fn watch_centre_hz(lo_hz: f64, hi_hz: f64, rate_hz: f64) -> f64 {
    let room = USABLE_SPAN * rate_hz / 2.0 - (hi_hz - lo_hz);
    if room < DC_CLEARANCE_HZ {
        return (lo_hz + hi_hz) / 2.0;
    }
    lo_hz - room.min(BELOW_HZ)
}

/// The band's stages, its spectra and what they say.
pub struct BandWatch {
    spec: BandSpec,
    /// Each channel's offset from the band's middle, None outside the span.
    offsets: Vec<Option<f64>>,
    nco: Nco,
    first: Option<StreamingDecimator>,
    last: StreamingDecimator,
    rate_hz: f64,
    mixed: Vec<Complex<f32>>,
    middle: Vec<Complex<f32>>,
    narrow: Vec<Complex<f32>>,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    scale: f64,
    frame: Vec<Complex<f32>>,
    sum: Vec<f64>,
    frames: usize,
    frames_per_level: usize,
}

impl BandWatch {
    /// The band `spec` in a stream at `rate_hz` around `centre_hz`.
    pub fn new(spec: BandSpec, centre_hz: f64, rate_hz: f64) -> Self {
        let mid = (spec.lo_hz + spec.hi_hz) / 2.0;
        let half = spec.channel_width_hz / 2.0;
        let usable = USABLE_SPAN * rate_hz / 2.0;
        let offsets = spec
            .channels_hz
            .iter()
            .map(|&hz| ((hz - centre_hz).abs() + half <= usable).then_some(hz - mid))
            .collect();
        let kept = (spec.hi_hz - spec.lo_hz) / 2.0 + half;
        let whole = ((rate_hz / BAND_RATE_HZ).floor() as usize).max(1);
        let last_factor = if whole >= 2 * LAST_FACTOR {
            LAST_FACTOR
        } else {
            whole
        };
        let first_factor = (whole / last_factor).max(1);
        let middle_hz = rate_hz / first_factor as f64;
        let out_hz = middle_hz / last_factor as f64;
        // Each stage passes the band and stops what would fold onto it.
        let stage = |input: f64, output: f64, d: usize| {
            let transition = ((output - 2.0 * kept) / input).max(0.01);
            let cutoff = (kept + transition * input / 2.0) / input;
            StreamingDecimator::new(design_lowpass_to_spec(cutoff, transition, STOPBAND_DB), d)
        };
        let first = (first_factor > 1).then(|| stage(rate_hz, middle_hz, first_factor));
        let last = stage(middle_hz, out_hz, last_factor);
        let window: Vec<f32> = (0..BINS)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / BINS as f64).cos()) as f32)
            .collect();
        let energy: f64 = window.iter().map(|&w| (w * w) as f64).sum();
        Self {
            offsets,
            nco: Nco::new(centre_hz - mid, rate_hz),
            first,
            last,
            rate_hz: out_hz,
            mixed: Vec::new(),
            middle: Vec::new(),
            narrow: Vec::new(),
            fft: FftPlanner::new().plan_fft_forward(BINS),
            scale: 1.0 / (BINS as f64 * energy),
            window,
            frame: Vec::with_capacity(BINS),
            sum: vec![0.0; BINS],
            frames: 0,
            frames_per_level: ((LEVEL_EVERY_S * out_hz / BINS as f64).round() as usize).max(4),
            spec,
        }
    }

    /// The rate the band runs at after its stages.
    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// How much of the stream one level covers, seconds: whole frames of
    /// the band, so about a tenth of a second and not exactly.
    pub fn level_every_s(&self) -> f64 {
        (self.frames_per_level * BINS) as f64 / self.rate_hz
    }

    /// A break in the stream: every stage and the spectrum start afresh.
    pub fn reset(&mut self) {
        self.nco.reset();
        if let Some(f) = &mut self.first {
            f.reset();
        }
        self.last.reset();
        self.frame.clear();
        self.sum.iter_mut().for_each(|s| *s = 0.0);
        self.frames = 0;
    }

    /// Take the next block; the levels, each time an averaged spectrum
    /// completes (the last of them, if a block completes more than one).
    pub fn push(&mut self, iq: &[Complex<f32>]) -> Option<Levels> {
        self.nco.mix_into(iq, &mut self.mixed);
        match &mut self.first {
            Some(f) => {
                f.process(&self.mixed, &mut self.middle);
                self.last.process(&self.middle, &mut self.narrow);
            }
            None => self.last.process(&self.mixed, &mut self.narrow),
        }
        let mut out = None;
        let narrow = std::mem::take(&mut self.narrow);
        for &z in &narrow {
            self.frame.push(z);
            if self.frame.len() == BINS {
                if let Some(l) = self.transform() {
                    out = Some(l);
                }
            }
        }
        self.narrow = narrow;
        out
    }

    fn transform(&mut self) -> Option<Levels> {
        for (z, &w) in self.frame.iter_mut().zip(&self.window) {
            *z *= w;
        }
        self.fft.process(&mut self.frame);
        for (s, z) in self.sum.iter_mut().zip(&self.frame) {
            *s += z.norm_sqr() as f64 * self.scale;
        }
        self.frame.clear();
        self.frames += 1;
        if self.frames < self.frames_per_level {
            return None;
        }
        let levels = self.read();
        self.sum.iter_mut().for_each(|s| *s = 0.0);
        self.frames = 0;
        Some(levels)
    }

    fn read(&self) -> Levels {
        let k = self.frames as f64;
        let bin = self.rate_hz / BINS as f64;
        let freq = |i: usize| {
            let k = if i < BINS / 2 {
                i as f64
            } else {
                i as f64 - BINS as f64
            };
            k * bin
        };
        let half_band = (self.spec.hi_hz - self.spec.lo_hz) / 2.0;
        let power = |i: usize| self.sum[i] / k;
        let mut band: Vec<(f64, f64)> = (0..BINS)
            .map(|i| (freq(i), power(i)))
            .filter(|(f, _)| f.abs() <= half_band)
            .collect();
        band.sort_by(|a, b| a.0.total_cmp(&b.0));
        let spectrum_dbfs = band
            .iter()
            .map(|(_, p)| (10.0 * p.max(1e-20).log10()) as f32)
            .collect();
        let mut quiet: Vec<f64> = band.iter().map(|(_, p)| *p).collect();
        quiet.sort_by(f64::total_cmp);
        let q = quiet[((quiet.len() - 1) as f64 * FLOOR_QUANTILE) as usize];
        // An average of K spectra of noise is Gamma-distributed with shape K;
        // its quantile over its mean, by Wilson and Hilferty.
        let bias = (1.0 - 1.0 / (9.0 * k) + FLOOR_QUANTILE_Z * (1.0 / (9.0 * k)).sqrt()).powi(3);
        let per_bin = q / bias;
        let half = self.spec.channel_width_hz / 2.0;
        let channel_bins = band.iter().filter(|(f, _)| f.abs() <= half).count().max(1);
        let channels = self
            .offsets
            .iter()
            .map(|off| {
                let off = (*off)?;
                let (inside, bins) = band
                    .iter()
                    .filter(|(f, _)| (f - off).abs() <= half)
                    .fold((0.0, 0usize), |(s, n), (_, p)| (s + p, n + 1));
                if bins == 0 || inside <= 0.0 || per_bin <= 0.0 {
                    return None;
                }
                let noise = per_bin * bins as f64;
                let over = (inside - noise).max(noise * 1e-3);
                Some(ChannelPower {
                    dbfs: 10.0 * inside.log10(),
                    snr_db: 10.0 * (over / noise).log10(),
                })
            })
            .collect();
        Levels {
            channels,
            spectrum_dbfs,
            floor_dbfs: 10.0 * (per_bin * channel_bins as f64).max(1e-20).log10(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monas_dsp::testkit::Rng;
    use num_complex::Complex;

    const RATE: f64 = 2_400_000.0;

    fn pmr() -> BandSpec {
        BandSpec {
            lo_hz: 446_000_000.0,
            hi_hz: 446_200_000.0,
            channels_hz: (0..16)
                .map(|i| 446_006_250.0 + 12_500.0 * i as f64)
                .collect(),
            channel_width_hz: 12_500.0,
        }
    }

    /// Noise whose power in one 12.5 kHz channel is `channel_power`, and a
    /// carrier at each `(hz, db over that)`, at a radio centred on `centre`.
    fn stream(centre: f64, carriers: &[(f64, f64)], secs: f64) -> Vec<Complex<f32>> {
        let n = (RATE * secs) as usize;
        let channel_power = 1e-7;
        let mut x = Rng::new(7).noise(n, channel_power * RATE / 12_500.0);
        for &(hz, db) in carriers {
            let a = (channel_power * 10f64.powf(db / 10.0)).sqrt();
            let w = std::f64::consts::TAU * (hz - centre) / RATE;
            for (k, z) in x.iter_mut().enumerate() {
                let p = w * k as f64;
                *z += Complex::new((a * p.cos()) as f32, (a * p.sin()) as f32);
            }
        }
        x
    }

    fn last_levels(w: &mut BandWatch, x: &[Complex<f32>]) -> Levels {
        let mut last = None;
        for block in x.chunks(65_536) {
            if let Some(l) = w.push(block) {
                last = Some(l);
            }
        }
        last.expect("a spectrum completed")
    }

    /// A level comes about every tenth of a second of the stream, and says
    /// exactly how long: the waterfall draws a row each.
    #[test]
    fn a_level_says_how_much_of_the_stream_it_covers() {
        for rate in [RATE, 2_000_000.0, 10_000_000.0] {
            let mut w = BandWatch::new(pmr(), 445_600_000.0, rate);
            let every = w.level_every_s();
            assert!((every - 0.1).abs() < 0.005, "{every} s at {rate}");
            let n = (rate * 2.0) as usize;
            let x = vec![Complex::new(1e-4f32, 0.0); n];
            let mut levels = 0;
            for block in x.chunks(65_536) {
                levels += usize::from(w.push(block).is_some());
            }
            let expected = (2.0 / every).floor() as usize;
            assert!(levels.abs_diff(expected) <= 1, "{levels} of {expected}");
        }
    }

    #[test]
    fn a_tone_on_channel_three_reads_on_three_and_nowhere_else() {
        let centre = 445_600_000.0;
        let mut w = BandWatch::new(pmr(), centre, RATE);
        let l = last_levels(&mut w, &stream(centre, &[(446_031_250.0, 30.0)], 0.6));
        for (i, c) in l.channels.iter().enumerate() {
            let snr = c.expect("every channel is in the span").snr_db;
            if i == 2 {
                assert!((snr - 30.0).abs() < 2.0, "channel 3 at {snr:.1} dB");
            } else {
                assert!(snr < 3.0, "channel {} at {snr:.1} dB", i + 1);
            }
        }
    }

    #[test]
    fn a_channel_outside_the_span_is_absent() {
        let centre = 433_920_000.0;
        let mut w = BandWatch::new(pmr(), centre, RATE);
        let l = last_levels(&mut w, &stream(centre, &[], 0.3));
        assert!(l.channels.iter().all(Option::is_none));
    }

    #[test]
    fn the_floor_holds_on_a_busy_band() {
        let centre = 445_600_000.0;
        let quiet = {
            let mut w = BandWatch::new(pmr(), centre, RATE);
            last_levels(&mut w, &stream(centre, &[], 0.6)).floor_dbfs
        };
        let busy: Vec<(f64, f64)> = pmr().channels_hz[..10]
            .iter()
            .map(|&hz| (hz, 30.0))
            .collect();
        let mut w = BandWatch::new(pmr(), centre, RATE);
        let floor = last_levels(&mut w, &stream(centre, &busy, 0.6)).floor_dbfs;
        assert!((floor - quiet).abs() < 2.0, "{floor:.1} against {quiet:.1}");
    }

    #[test]
    fn the_centre_keeps_the_band_off_dc() {
        assert_eq!(watch_centre_hz(446.0e6, 446.2e6, 2.4e6), 445.6e6);
        let c = watch_centre_hz(446.0e6, 446.2e6, 20e6);
        assert!(446.0e6 - c >= 100e3 && 446.2e6 - c <= 0.4 * 20e6, "{c}");
    }
}
