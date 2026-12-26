// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What you hear, as a picture: a spectrogram of the sound itself.
//!
//! **Bands, not bins.** A voice's formants and a song's instruments sit an
//! octave apart at the bottom and kilohertz apart at the top, so the bands
//! are spaced evenly on a log scale from [`LOW_HZ`] to [`HIGH_HZ`]; each
//! column is the mean power in each band over one window, in dB under full
//! scale. A band no bin falls into (at the bottom, on a slow sound) borrows
//! its nearest bin, so no band is ever empty.
//!
//! **Twice, from one transform.** [`Spectrogram::columns`] is the sound for
//! an API and for a terminal's characters. [`Spectrogram::fine`] is the same
//! sound for a picture in pixels, in more bands and more columns. The window
//! is padded with [`PAD`] times its length, which reads the same spectrum at
//! points in between; every `PAD`th bin is the bin there was without it.

use std::collections::VecDeque;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// The lowest and highest frequency drawn, Hz: below a voice, and the top of
/// broadcast FM's audio.
pub const LOW_HZ: f64 = 200.0;
pub const HIGH_HZ: f64 = 15_000.0;
/// Bands to a column.
pub const BANDS: usize = 32;
/// The time a column stands for, and how much is kept, seconds.
pub const COLUMN_S: f64 = 0.05;
pub const KEPT_S: f64 = 4.0;
/// The same of the fine columns: a whole number of them to a column, and
/// enough kept for a panel a few hundred pixels wide at one pixel each.
pub const FINE_BANDS: usize = 160;
pub const FINE_COLUMN_S: f64 = COLUMN_S / FINE_A_COLUMN as f64;
pub const FINE_KEPT: usize = 640;
const FINE_A_COLUMN: usize = 4;
/// How many times its length the window is padded to.
const PAD: usize = 4;
/// The floor a silent band reads, dB under full scale.
pub const FLOOR_DB: f32 = -120.0;

/// A running spectrogram of one channel of sound.
pub struct Spectrogram {
    rate_hz: f64,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    held: Vec<f32>,
    hop: usize,
    /// Each band's first and last bin, inclusive.
    bands: Vec<(usize, usize)>,
    /// The fine bands', in bins of the padded transform.
    fine_bands: Vec<(usize, usize)>,
    edges_hz: Arc<Vec<f32>>,
    columns: VecDeque<Vec<f32>>,
    fine: VecDeque<Arc<[f32]>>,
    /// Fine columns still to come before the next column.
    until_column: usize,
    scratch: Vec<Complex<f32>>,
}

impl Spectrogram {
    /// A spectrogram of sound at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let n = (rate_hz / 25.0).round().max(256.0) as usize;
        let n = n.next_power_of_two();
        let top = HIGH_HZ.min(rate_hz / 2.0 * 0.98);
        let edges = |bands: usize| -> Vec<f64> {
            (0..=bands)
                .map(|i| LOW_HZ * (top / LOW_HZ).powf(i as f64 / bands as f64))
                .collect()
        };
        // Each band's bins in a transform of `len`.
        let bins = |edges: &[f64], len: usize| -> Vec<(usize, usize)> {
            let bin_hz = rate_hz / len as f64;
            let last_bin = len / 2;
            edges
                .windows(2)
                .map(|e| {
                    let a = ((e[0] / bin_hz).ceil() as usize).min(last_bin);
                    let b = (((e[1] / bin_hz).floor() as usize).max(a)).min(last_bin);
                    (a, b)
                })
                .collect()
        };
        let coarse = edges(BANDS);
        let window = (0..n)
            .map(|i| {
                let x = std::f64::consts::TAU * i as f64 / n as f64;
                (0.5 - 0.5 * x.cos()) as f32
            })
            .collect();
        Self {
            rate_hz,
            fft: FftPlanner::new().plan_fft_forward(n * PAD),
            window,
            held: Vec::new(),
            hop: (FINE_COLUMN_S * rate_hz).round().max(1.0) as usize,
            bands: bins(&coarse, n),
            fine_bands: bins(&edges(FINE_BANDS), n * PAD),
            edges_hz: Arc::new(coarse.iter().map(|&e| e as f32).collect()),
            columns: VecDeque::new(),
            fine: VecDeque::new(),
            until_column: 0,
            scratch: vec![Complex::new(0.0, 0.0); n * PAD],
        }
    }

    /// The rate it was built for.
    pub fn rate_hz(&self) -> f64 {
        self.rate_hz
    }

    /// The bands' edges, Hz, `BANDS + 1` of them, lowest first.
    pub fn edges_hz(&self) -> Arc<Vec<f32>> {
        Arc::clone(&self.edges_hz)
    }

    /// Take the next sound, and make the columns it completes.
    pub fn take(&mut self, sound: &[f32]) {
        self.held.extend_from_slice(sound);
        let n = self.window.len();
        let norm = {
            // A full-scale sine in one bin of a Hann window reads 0 dB.
            let gain: f32 = self.window.iter().sum::<f32>() / 2.0;
            1.0 / (gain * gain)
        };
        while self.held.len() >= n {
            for (s, (x, w)) in self
                .scratch
                .iter_mut()
                .zip(self.held.iter().zip(&self.window))
            {
                *s = Complex::new(x * w, 0.0);
            }
            self.scratch[n..].fill(Complex::new(0.0, 0.0));
            self.fft.process(&mut self.scratch);
            let level = |&(a, b): &(usize, usize), step: usize| {
                let p: f32 = (a..=b)
                    .map(|bin| self.scratch[bin * step].norm_sqr())
                    .sum::<f32>()
                    / (b - a + 1) as f32;
                (10.0 * (p * norm).max(1e-30).log10()).max(FLOOR_DB)
            };
            self.fine
                .push_back(self.fine_bands.iter().map(|b| level(b, 1)).collect());
            while self.fine.len() > FINE_KEPT {
                self.fine.pop_front();
            }
            if self.until_column == 0 {
                self.until_column = FINE_A_COLUMN;
                self.columns
                    .push_back(self.bands.iter().map(|b| level(b, PAD)).collect());
                while self.columns.len() as f64 > KEPT_S / COLUMN_S {
                    self.columns.pop_front();
                }
            }
            self.until_column -= 1;
            self.held.drain(..self.hop.min(self.held.len()));
        }
    }

    /// The columns kept, oldest first, each `BANDS` values lowest band first.
    pub fn columns(&self) -> &VecDeque<Vec<f32>> {
        &self.columns
    }

    /// The fine columns kept, oldest first, each [`FINE_BANDS`] values over
    /// the same span of frequencies, [`FINE_COLUMN_S`] apart.
    pub fn fine(&self) -> &VecDeque<Arc<[f32]>> {
        &self.fine
    }

    /// Forget the sound so far.
    pub fn reset(&mut self) {
        self.held.clear();
        self.columns.clear();
        self.fine.clear();
        self.until_column = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn tone(rate: f64, hz: f64, amp: f64, seconds: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize)
            .map(|i| (amp * (TAU * hz * i as f64 / rate).sin()) as f32)
            .collect()
    }

    fn band_of(s: &Spectrogram, hz: f32) -> usize {
        s.edges_hz()
            .windows(2)
            .position(|e| (e[0]..e[1]).contains(&hz))
            .unwrap()
    }

    #[test]
    fn a_tone_lights_its_band_at_its_level_and_no_other() {
        let rate = 48_000.0;
        let mut s = Spectrogram::new(rate);
        s.take(&tone(rate, 1_000.0, 0.5, 1.0));
        let col = s.columns().back().unwrap();
        let b = band_of(&s, 1_000.0);
        // A half-scale sine is 6 dB down; spread over its band's bins, it
        // reads that less the band's width in bins, so only its rank is held.
        let loudest = (0..BANDS)
            .max_by(|&i, &j| col[i].total_cmp(&col[j]))
            .unwrap();
        assert_eq!(loudest, b);
        for (i, v) in col.iter().enumerate() {
            if i + 2 < b || i > b + 2 {
                assert!(*v < col[b] - 40.0, "band {i} at {v} against {}", col[b]);
            }
        }
    }

    #[test]
    fn a_column_every_50_ms_and_4_s_kept() {
        let rate = 50_000.0;
        let mut s = Spectrogram::new(rate);
        s.take(&tone(rate, 500.0, 0.1, 1.0));
        let n = s.columns().len();
        assert!((15..=20).contains(&n), "{n} columns in a second");
        s.take(&tone(rate, 500.0, 0.1, 6.0));
        assert_eq!(s.columns().len(), (KEPT_S / COLUMN_S) as usize);
        assert_eq!(s.edges_hz().len(), BANDS + 1);
        assert!(s.columns().iter().all(|c| c.len() == BANDS));
    }

    /// The fine columns tell apart what the others draw as one: two tones a
    /// tenth apart, and a click a fortieth of a second long.
    #[test]
    fn the_fine_columns_tell_more_apart() {
        let rate = 48_000.0;
        let mut s = Spectrogram::new(rate);
        let two: Vec<f32> = tone(rate, 1_000.0, 0.3, 1.0)
            .iter()
            .zip(tone(rate, 1_100.0, 0.3, 1.0))
            .map(|(a, b)| a + b)
            .collect();
        s.take(&two);
        let col = s.fine().back().unwrap();
        assert_eq!(col.len(), FINE_BANDS);
        let at =
            |hz: f64| ((hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * FINE_BANDS as f64) as usize;
        let (a, mid, b) = (at(1_000.0), at(1_050.0), at(1_100.0));
        for tone in [a, b] {
            let near = col[tone - 1..=tone + 1]
                .iter()
                .fold(f32::MIN, |m, &v| m.max(v));
            assert!(near > col[mid] + 6.0, "{near} against {} between", col[mid]);
        }
        let ratio = s.fine().len() as f64 / s.columns().len() as f64;
        assert!((3.5..=4.5).contains(&ratio), "{ratio} fine to a column");
        s.take(&vec![0.0; (rate * 9.0) as usize]);
        assert_eq!(s.fine().len(), FINE_KEPT);
        s.reset();
        assert!(s.fine().is_empty() && s.columns().is_empty());
    }

    #[test]
    fn silence_reads_the_floor() {
        let mut s = Spectrogram::new(48_000.0);
        s.take(&[0.0; 48_000]);
        assert!(s.columns().back().unwrap().iter().all(|&v| v == FLOOR_DB));
    }
}
