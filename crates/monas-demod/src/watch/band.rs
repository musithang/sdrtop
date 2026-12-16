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
//! **A band of any width.** The rate it is slowed to is the least that
//! holds it, and never under [`BAND_RATE_HZ`]: a 700 kHz shortwave band is
//! not slowed at all on a radio running at 912 kS/s. The spectrum is as
//! fine as the band asks, a power of two of bins no wider than its
//! `bin_hz`.
//!
//! **A channel, or a carrier.** A channel of voice is measured over its
//! width. A broadcast station's carrier is measured in the strongest bin
//! within [`CARRIER_HZ`] of its raster frequency, and [`heard`] counts it
//! only where it stands over its raster neighbours, so its own sidebands,
//! which land on the frequencies beside it, are not taken for stations.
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
pub const USABLE_SPAN: f64 = 0.8;
/// The fewest bins in one spectrum of the band.
const MIN_BINS: usize = 256;
/// How far from its raster frequency a carrier is looked for, Hz: a
/// broadcaster's error and a receiver's together.
pub const CARRIER_HZ: f64 = 500.0;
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
pub const DC_CLEARANCE_HZ: f64 = 100_000.0;
/// How far below the band the radio sits when it can, Hz.
pub const BELOW_HZ: f64 = 400_000.0;

/// A band of channels, all the same width.
#[derive(Clone, Debug, PartialEq)]
pub struct BandSpec {
    pub lo_hz: f64,
    pub hi_hz: f64,
    pub channels_hz: Vec<f64>,
    pub channel_width_hz: f64,
    /// The widest a bin of the band's spectrum may be, Hz.
    pub bin_hz: f64,
    pub measure: Measure,
}

/// How a channel's level is read from the band's spectrum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Everything inside the channel's width: voice on a channel.
    Channel,
    /// The strongest bin within [`CARRIER_HZ`] of the frequency: a
    /// broadcast station's carrier.
    Carrier,
}

/// Whether a carrier stands on channel `i`: `open_db` or more over the
/// floor, and not under either of its neighbours on the raster.
pub fn heard(levels: &Levels, i: usize, open_db: f64) -> bool {
    let snr = |j: usize| levels.channels.get(j).copied().flatten().map(|c| c.snr_db);
    let Some(here) = snr(i) else {
        return false;
    };
    let below = i.checked_sub(1).and_then(snr);
    here >= open_db && below.is_none_or(|b| here >= b) && snr(i + 1).is_none_or(|a| here >= a)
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
    bins: usize,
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
        let target = BAND_RATE_HZ.max(2.0 * kept / USABLE_SPAN);
        let whole = ((rate_hz / target).floor() as usize).max(1);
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
        let bins = ((out_hz / spec.bin_hz).ceil() as usize)
            .next_power_of_two()
            .max(MIN_BINS);
        let window: Vec<f32> = (0..bins)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / bins as f64).cos()) as f32)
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
            fft: FftPlanner::new().plan_fft_forward(bins),
            bins,
            scale: 1.0 / (bins as f64 * energy),
            window,
            frame: Vec::with_capacity(bins),
            sum: vec![0.0; bins],
            frames: 0,
            frames_per_level: ((LEVEL_EVERY_S * out_hz / bins as f64).round() as usize).max(4),
            spec,
        }
    }

    /// The rate the band runs at after its stages.
    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// The band as the last [`BandWatch::push`] slowed it, at
    /// [`BandWatch::rate_hz`], centred on the band's middle: what the lanes
    /// are cut from.
    pub fn band_iq(&self) -> &[Complex<f32>] {
        &self.narrow
    }

    /// Each channel's offset from the band's middle, Hz; None where the
    /// radio's span does not hold it.
    pub fn offsets(&self) -> &[Option<f64>] {
        &self.offsets
    }

    /// The width of one bin of the band's spectrum, Hz.
    pub fn bin_hz(&self) -> f64 {
        self.rate_hz / self.bins as f64
    }

    /// How much of the stream one level covers, seconds: whole frames of
    /// the band, so about a tenth of a second and not exactly.
    pub fn level_every_s(&self) -> f64 {
        (self.frames_per_level * self.bins) as f64 / self.rate_hz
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
            if self.frame.len() == self.bins {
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
        let n = self.bins;
        let bin = self.rate_hz / n as f64;
        let freq = |i: usize| {
            let k = if i < n / 2 {
                i as f64
            } else {
                i as f64 - n as f64
            };
            k * bin
        };
        let half_band = (self.spec.hi_hz - self.spec.lo_hz) / 2.0;
        let power = |i: usize| self.sum[i] / k;
        let mut band: Vec<(f64, f64)> = (0..n)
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
                if self.spec.measure == Measure::Carrier {
                    let peak = band
                        .iter()
                        .filter(|(f, _)| (f - off).abs() <= CARRIER_HZ.max(bin / 2.0))
                        .map(|(_, p)| *p)
                        .fold(None, |m: Option<f64>, p| Some(m.map_or(p, |m| m.max(p))))?;
                    if peak <= 0.0 || per_bin <= 0.0 {
                        return None;
                    }
                    let over = (peak - per_bin).max(per_bin * 1e-3);
                    return Some(ChannelPower {
                        dbfs: 10.0 * peak.log10(),
                        snr_db: 10.0 * (over / per_bin).log10(),
                    });
                }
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
            bin_hz: 1_000.0,
            measure: Measure::Channel,
        }
    }

    /// A shortwave band's carriers, every 5 kHz from `lo_khz` to `hi_khz`.
    fn shortwave(lo_khz: u32, hi_khz: u32) -> BandSpec {
        BandSpec {
            lo_hz: lo_khz as f64 * 1e3,
            hi_hz: hi_khz as f64 * 1e3,
            channels_hz: (lo_khz..=hi_khz)
                .step_by(5)
                .map(|k| k as f64 * 1e3)
                .collect(),
            channel_width_hz: 9_000.0,
            bin_hz: 250.0,
            measure: Measure::Carrier,
        }
    }

    /// Noise at `rate` whose power in 12.5 kHz is 1e-7, and an AM station at
    /// each `(hz, carrier dB over that, tone Hz, depth)`, around `centre`.
    fn stations(
        rate: f64,
        centre: f64,
        carriers: &[(f64, f64, f64, f64)],
        secs: f64,
    ) -> Vec<Complex<f32>> {
        let n = (rate * secs) as usize;
        let channel_power = 1e-7;
        let mut x = Rng::new(11).noise(n, channel_power * rate / 12_500.0);
        for &(hz, db, tone, depth) in carriers {
            let a = (channel_power * 10f64.powf(db / 10.0)).sqrt();
            let w = std::f64::consts::TAU * (hz - centre) / rate;
            let wt = std::f64::consts::TAU * tone / rate;
            for (k, z) in x.iter_mut().enumerate() {
                let (p, env) = (w * k as f64, a * (1.0 + depth * (wt * k as f64).cos()));
                *z += Complex::new((env * p.cos()) as f32, (env * p.sin()) as f32);
            }
        }
        x
    }

    fn index(spec: &BandSpec, khz: u32) -> usize {
        spec.channels_hz
            .iter()
            .position(|&hz| hz == khz as f64 * 1e3)
            .expect("on the raster")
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

    /// The floor is on the scale of the stream the lanes are cut from, in
    /// a channel's width: it is the noise their noise reduction is told.
    #[test]
    fn the_floor_is_the_band_streams_own_noise() {
        let centre = 445_600_000.0;
        let mut w = BandWatch::new(pmr(), centre, RATE);
        let floor = last_levels(&mut w, &stream(centre, &[], 0.6)).floor_dbfs;
        let iq = w.band_iq();
        // The middle of the band alone: the watch's own filter slopes off
        // toward its edges.
        let mut narrow = Vec::new();
        StreamingDecimator::new(design_lowpass_to_spec(0.1, 0.05, 60.0), 1)
            .process(iq, &mut narrow);
        let tail = &narrow[narrow.len() / 4..];
        let power = tail.iter().map(|z| f64::from(z.norm_sqr())).sum::<f64>() / tail.len() as f64;
        let density = power / (0.2 * w.rate_hz());
        let expected = 10.0 * (density * 12_500.0).log10();
        assert!(
            (floor - expected).abs() < 1.0,
            "{floor:.1} against {expected:.1}"
        );
    }

    /// What the watch slows the band to is what the lanes are cut from:
    /// channel three's station comes out of lane three, and only there.
    #[test]
    fn the_band_stream_feeds_the_lanes() {
        let centre = 445_600_000.0;
        let mut w = BandWatch::new(pmr(), centre, RATE);
        let x = stations(RATE, centre, &[(446_031_250.0, 40.0, 1_000.0, 0.8)], 2.0);
        let mut lanes = crate::watch::LaneCutter::new(w.offsets(), w.rate_hz(), 5_000.0);
        let mut out = vec![Vec::new(); 16];
        let mut sound = vec![Vec::new(); 16];
        for block in x.chunks(65_536) {
            w.push(block);
            assert!(!w.band_iq().is_empty());
            lanes.push(w.band_iq(), &mut out);
            for (s, o) in sound.iter_mut().zip(&out) {
                s.extend_from_slice(o);
            }
        }
        let rms = |v: &[f32]| {
            let tail = &v[v.len() / 2..];
            (tail.iter().map(|&a| (a as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt()
        };
        // 0.8 of full scale as a sine.
        assert!(
            (rms(&sound[2]) - 0.8 / 2f64.sqrt()).abs() < 0.08,
            "{}",
            rms(&sound[2])
        );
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

    #[test]
    fn a_wide_band_fits_its_decimation() {
        let spec = shortwave(15_100, 15_800);
        let centre = watch_centre_hz(spec.lo_hz, spec.hi_hz, 912_000.0);
        let mut w = BandWatch::new(spec.clone(), centre, 912_000.0);
        let l = last_levels(&mut w, &stations(912_000.0, centre, &[], 0.3));
        assert!(l.channels.iter().all(Option::is_some), "19 m fits 912 kS/s");
        let mut w = BandWatch::new(spec.clone(), centre, 768_000.0);
        let l = last_levels(&mut w, &stations(768_000.0, centre, &[], 0.3));
        assert!(l.channels[0].is_none() && l.channels[l.channels.len() - 1].is_none());
        assert!(
            l.channels[index(&spec, 15_450)].is_some(),
            "the middle is still in"
        );
    }

    #[test]
    fn the_bins_are_as_fine_as_asked() {
        let spec = shortwave(7_200, 7_450);
        let w = BandWatch::new(spec, 7_100_000.0, 912_000.0);
        assert!(w.bin_hz() <= 250.0, "{} Hz", w.bin_hz());
        let every = w.level_every_s();
        assert!((every - 0.1).abs() < 0.01, "{every} s");
        let pmr = BandWatch::new(pmr(), 445_600_000.0, RATE);
        assert!(pmr.bin_hz() <= 1_000.0);
    }

    #[test]
    fn a_carriers_sidebands_do_not_light_its_neighbours() {
        // A 5 kHz tone at 30 % puts the sidebands right on 7200 and 7210.
        let spec = shortwave(7_200, 7_450);
        let centre = 7_100_000.0;
        let mut w = BandWatch::new(spec.clone(), centre, 912_000.0);
        let x = stations(912_000.0, centre, &[(7_205_000.0, 40.0, 5_000.0, 0.3)], 0.5);
        let l = last_levels(&mut w, &x);
        let snr = |k| l.channels[index(&spec, k)].unwrap().snr_db;
        assert!(
            snr(7_200) > 10.0,
            "the sideband is there: {:.1} dB",
            snr(7_200)
        );
        assert!(heard(&l, index(&spec, 7_205), 10.0));
        assert!(!heard(&l, index(&spec, 7_200), 10.0));
        assert!(!heard(&l, index(&spec, 7_210), 10.0));
        assert!(!heard(&l, index(&spec, 7_300), 10.0), "nothing there");
    }

    #[test]
    fn two_stations_ten_khz_apart_are_both_heard() {
        let spec = shortwave(7_200, 7_450);
        let centre = 7_100_000.0;
        let mut w = BandWatch::new(spec.clone(), centre, 912_000.0);
        let x = stations(
            912_000.0,
            centre,
            &[
                (7_205_000.0, 30.0, 1_000.0, 0.3),
                (7_215_000.0, 25.0, 2_000.0, 0.3),
            ],
            0.5,
        );
        let l = last_levels(&mut w, &x);
        assert!(heard(&l, index(&spec, 7_205), 10.0));
        assert!(heard(&l, index(&spec, 7_215), 10.0));
        assert!(!heard(&l, index(&spec, 7_210), 10.0));
        let (a, b) = (
            l.channels[index(&spec, 7_205)].unwrap().snr_db,
            l.channels[index(&spec, 7_215)].unwrap().snr_db,
        );
        assert!((a - b - 5.0).abs() < 1.5, "{a:.1} and {b:.1}: 5 dB apart");
    }
}
