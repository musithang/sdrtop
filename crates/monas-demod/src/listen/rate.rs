// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! From the sound's own rate to the output's, at a ratio that can be nudged
//! by parts per million while it runs.

/// Kernel phases between two input samples; the kernel between two phases
/// is interpolated.
const PHASES: usize = 256;
/// Samples the kernel spans, of the slower of the two rates: the filter's
/// edge is as steep as the slower side needs, however far the sound comes
/// down.
const TAPS: usize = 32;
/// How deep the kernel stops images and aliases, dB.
const STOPBAND_DB: f64 = 70.0;
/// The kernel's cutoff, as a share of the lower of the two Nyquist rates.
const CUTOFF_SHARE: f64 = 0.9;
/// The furthest the ratio may be nudged: a sound card further out than this
/// is broken, not slow.
const MAX_ADJUST_PPM: f64 = 1_000.0;

/// Converts left and right from one rate to another.
///
/// **One windowed-sinc kernel at every fraction of a sample.** The output's
/// place on the input's time line moves by `in / out` each sample; the kernel
/// at that fraction (interpolated between two of its tabulated phases) gives
/// the output. The same machinery then follows a sound card's clock: a few
/// parts per million on the step, with nothing to redesign.
pub struct RateConverter {
    in_hz: f64,
    out_hz: f64,
    adjust_ppm: f64,
    /// Input samples the kernel spans, even: [`TAPS`] going up, more going
    /// down.
    taps: usize,
    /// `PHASES + 1` kernels of `taps` taps; the last is the first moved on
    /// by one sample, so interpolation never wraps.
    table: Vec<Vec<f32>>,
    /// The input not yet past the kernel, left and right.
    held: Vec<[f32; 2]>,
    /// The next output's place on the input's time line, in input samples
    /// from the first held one.
    at: f64,
}

impl RateConverter {
    /// A converter from `in_hz` to `out_hz`, or why there cannot be one.
    pub fn new(in_hz: f64, out_hz: f64) -> Result<Self, String> {
        if !(in_hz.is_finite() && out_hz.is_finite() && in_hz > 0.0 && out_hz > 0.0) {
            return Err(format!("no conversion from {in_hz} Hz to {out_hz} Hz"));
        }
        let taps = 2 * ((TAPS / 2) as f64 * (in_hz / out_hz).max(1.0)).ceil() as usize;
        let cutoff = CUTOFF_SHARE * 0.5 * (out_hz / in_hz).min(1.0);
        let beta = monas_dsp::fir::kaiser_beta(STOPBAND_DB);
        let window = |t: f64| {
            let r = t / (taps as f64 / 2.0);
            if r.abs() >= 1.0 {
                0.0
            } else {
                bessel_i0(beta * (1.0 - r * r).sqrt()) / bessel_i0(beta)
            }
        };
        let kernel = |t: f64| {
            let x = 2.0 * cutoff * t;
            let sinc = if x.abs() < 1e-12 {
                1.0
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
            };
            2.0 * cutoff * sinc * window(t)
        };
        let table = (0..=PHASES)
            .map(|p| {
                let mu = p as f64 / PHASES as f64;
                let row: Vec<f64> = (0..taps)
                    .map(|j| kernel(j as f64 - (taps / 2) as f64 + 1.0 - mu))
                    .collect();
                let sum: f64 = row.iter().sum();
                row.iter().map(|t| (t / sum) as f32).collect()
            })
            .collect();
        Ok(Self {
            in_hz,
            out_hz,
            adjust_ppm: 0.0,
            taps,
            table,
            held: Vec::new(),
            at: (taps / 2 - 1) as f64,
        })
    }

    /// Produce this many parts per million more output for the same input:
    /// how the output follows a sound card whose clock runs fast or slow.
    /// Held to a thousand either way.
    pub fn set_adjust_ppm(&mut self, ppm: f64) {
        if ppm.is_finite() {
            self.adjust_ppm = ppm.clamp(-MAX_ADJUST_PPM, MAX_ADJUST_PPM);
        }
    }

    /// The adjustment in force.
    pub fn adjust_ppm(&self) -> f64 {
        self.adjust_ppm
    }

    /// The next block of left and right, converted, in `out_left` and
    /// `out_right`.
    pub fn process(
        &mut self,
        left: &[f32],
        right: &[f32],
        out_left: &mut Vec<f32>,
        out_right: &mut Vec<f32>,
    ) {
        out_left.clear();
        out_right.clear();
        self.held
            .extend(left.iter().zip(right).map(|(&l, &r)| [l, r]));
        let step = self.in_hz / self.out_hz / (1.0 + self.adjust_ppm * 1e-6);
        loop {
            let i = self.at.floor();
            let first = i as usize + 1 - self.taps / 2;
            if first + self.taps > self.held.len() {
                break;
            }
            let place = (self.at - i) * PHASES as f64;
            let p = (place.floor() as usize).min(PHASES - 1);
            let frac = (place - p as f64) as f32;
            let (a, b) = (&self.table[p], &self.table[p + 1]);
            let (mut l, mut r) = (0.0f32, 0.0f32);
            let held = &self.held[first..first + self.taps];
            for ((x, a), b) in held.iter().zip(a).zip(b) {
                let h = a + frac * (b - a);
                l += h * x[0];
                r += h * x[1];
            }
            out_left.push(l);
            out_right.push(r);
            self.at += step;
        }
        // Drop what no later output will reach.
        let keep_from = (self.at.floor() as usize + 1)
            .saturating_sub(self.taps / 2)
            .min(self.held.len());
        self.held.drain(..keep_from);
        self.at -= keep_from as f64;
    }

    /// Forget the stream so far.
    pub fn reset(&mut self) {
        self.held.clear();
        self.at = (self.taps / 2 - 1) as f64;
    }
}

/// The modified Bessel function of the first kind, order zero, by its series.
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, half) = (1.0, 1.0, x / 2.0);
    for k in 1..64 {
        term *= half / k as f64;
        let add = term * term;
        sum += add;
        if add < 1e-16 * sum {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn tone(rate: f64, hz: f64, seconds: f64, amplitude: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize)
            .map(|n| (amplitude * (TAU * hz * n as f64 / rate).sin()) as f32)
            .collect()
    }

    fn level(x: &[f32], rate: f64, hz: f64) -> f64 {
        let x = &x[x.len() / 4..];
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &v) in x.iter().enumerate() {
            let p = TAU * hz * n as f64 / rate;
            re += v as f64 * p.cos();
            im += v as f64 * p.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn convert(converter: &mut RateConverter, left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r, mut all_l, mut all_r) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (a, b) in left.chunks(4_096).zip(right.chunks(4_096)) {
            converter.process(a, b, &mut l, &mut r);
            all_l.extend_from_slice(&l);
            all_r.extend_from_slice(&r);
        }
        (all_l, all_r)
    }

    #[test]
    fn am_sound_is_brought_up_to_48_khz_unchanged() {
        let mut converter = RateConverter::new(24_000.0, 48_000.0).unwrap();
        let input = tone(24_000.0, 1_000.0, 1.0, 0.5);
        let (left, right) = convert(&mut converter, &input, &input);
        assert!(
            (left.len() as f64 - 48_000.0).abs() < 64.0,
            "{}",
            left.len()
        );
        let heard = level(&left, 48_000.0, 1_000.0);
        assert!((20.0 * (heard / 0.5).log10()).abs() < 0.2, "{heard}");
        assert_eq!(left, right);
    }

    #[test]
    fn broadcast_sound_comes_down_to_48_khz_flat_to_15_khz() {
        for hz in [1_000.0, 15_000.0] {
            let mut converter = RateConverter::new(50_000.0, 48_000.0).unwrap();
            let input = tone(50_000.0, hz, 1.0, 0.5);
            let (left, _) = convert(&mut converter, &input, &input);
            let heard = level(&left, 48_000.0, hz);
            assert!((20.0 * (heard / 0.5).log10()).abs() < 0.5, "{hz}: {heard}");
        }
    }

    #[test]
    fn a_nudge_in_ppm_makes_that_much_more_sound() {
        let mut converter = RateConverter::new(50_000.0, 48_000.0).unwrap();
        converter.set_adjust_ppm(200.0);
        let input = vec![0.0; 250_000];
        let (left, _) = convert(&mut converter, &input, &input);
        let expected = 5.0 * 48_000.0 * (1.0 + 200e-6);
        assert!(
            (left.len() as f64 - expected).abs() < 64.0,
            "{} against {expected}",
            left.len()
        );
    }

    #[test]
    fn left_and_right_stay_apart() {
        let mut converter = RateConverter::new(48_000.0, 48_000.0).unwrap();
        let left_in = tone(48_000.0, 1_000.0, 0.5, 0.5);
        let right_in = vec![0.0; left_in.len()];
        let (left, right) = convert(&mut converter, &left_in, &right_in);
        assert!(level(&left, 48_000.0, 1_000.0) > 0.45);
        assert!(level(&right, 48_000.0, 1_000.0) < 1e-6);
    }

    #[test]
    fn blocks_of_any_size_make_the_same_sound_as_one() {
        let input = tone(50_000.0, 3_100.0, 0.3, 0.5);
        let mut whole = RateConverter::new(50_000.0, 48_000.0).unwrap();
        whole.set_adjust_ppm(-150.0);
        let (mut once, mut once_r) = (Vec::new(), Vec::new());
        whole.process(&input, &input, &mut once, &mut once_r);
        let mut parts = RateConverter::new(50_000.0, 48_000.0).unwrap();
        parts.set_adjust_ppm(-150.0);
        let (joined, _) = convert(&mut parts, &input, &input);
        assert!(!once.is_empty());
        assert_eq!(once.len(), joined.len());
        for (a, b) in once.iter().zip(&joined) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn a_rate_that_is_not_one_is_refused() {
        assert!(RateConverter::new(0.0, 48_000.0).is_err());
        assert!(RateConverter::new(48_000.0, f64::NAN).is_err());
    }

    /// Sound kept at 8 kHz, as the last two minutes are, keeps its voice to
    /// 3 kHz and takes in nothing from over its own top: from 48 kHz, 3 kHz
    /// was 3.3 dB down and 4.7 kHz folded onto 3.3 only 14 dB under it.
    #[test]
    fn sound_brought_down_to_8_khz_is_flat_and_folds_nothing() {
        for rate in [12_000.0, 18_750.0, 24_000.0, 48_000.0, 52_083.25] {
            let heard = |hz: f64, at: f64| {
                let mut converter = RateConverter::new(rate, 8_000.0).unwrap();
                let x = tone(rate, hz, 1.0, 0.5);
                let (y, _) = convert(&mut converter, &x, &x);
                20.0 * (level(&y, 8_000.0, at) / 0.5).log10()
            };
            for hz in [300.0, 1_000.0, 2_000.0, 3_000.0] {
                let off = heard(hz, hz);
                assert!(off.abs() < 0.3, "{rate}: {hz} Hz at {off:+.1} dB");
            }
            for hz in [4_700.0, 5_000.0, 5_900.0, 7_000.0, 13_000.0] {
                if hz < 0.49 * rate {
                    let at = ((hz + 4_000.0) % 8_000.0 - 4_000.0).abs();
                    let folded = heard(hz, at);
                    assert!(folded < -60.0, "{rate}: {hz} Hz on {at} at {folded:.1} dB");
                }
            }
        }
    }
}
