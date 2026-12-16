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
    edges_hz: Arc<Vec<f32>>,
    columns: VecDeque<Vec<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Spectrogram {
    /// A spectrogram of sound at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let n = (rate_hz / 25.0).round().max(256.0) as usize;
        let n = n.next_power_of_two();
        let bin_hz = rate_hz / n as f64;
        let top = HIGH_HZ.min(rate_hz / 2.0 * 0.98);
        let edges: Vec<f64> = (0..=BANDS)
            .map(|i| LOW_HZ * (top / LOW_HZ).powf(i as f64 / BANDS as f64))
            .collect();
        let last_bin = n / 2;
        let bands = edges
            .windows(2)
            .map(|e| {
                let a = ((e[0] / bin_hz).ceil() as usize).min(last_bin);
                let b = (((e[1] / bin_hz).floor() as usize).max(a)).min(last_bin);
                (a, b)
            })
            .collect();
        let window = (0..n)
            .map(|i| {
                let x = std::f64::consts::TAU * i as f64 / n as f64;
                (0.5 - 0.5 * x.cos()) as f32
            })
            .collect();
        Self {
            rate_hz,
            fft: FftPlanner::new().plan_fft_forward(n),
            window,
            held: Vec::new(),
            hop: (COLUMN_S * rate_hz).round() as usize,
            bands,
            edges_hz: Arc::new(edges.iter().map(|&e| e as f32).collect()),
            columns: VecDeque::new(),
            scratch: vec![Complex::new(0.0, 0.0); n],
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
            self.fft.process(&mut self.scratch);
            let column = self
                .bands
                .iter()
                .map(|&(a, b)| {
                    let p: f32 = self.scratch[a..=b]
                        .iter()
                        .map(|z| z.norm_sqr())
                        .sum::<f32>()
                        / (b - a + 1) as f32;
                    (10.0 * (p * norm).max(1e-30).log10()).max(FLOOR_DB)
                })
                .collect();
            self.columns.push_back(column);
            while self.columns.len() as f64 > KEPT_S / COLUMN_S {
                self.columns.pop_front();
            }
            self.held.drain(..self.hop.min(self.held.len()));
        }
    }

    /// The columns kept, oldest first, each `BANDS` values lowest band first.
    pub fn columns(&self) -> &VecDeque<Vec<f32>> {
        &self.columns
    }

    /// Forget the sound so far.
    pub fn reset(&mut self) {
        self.held.clear();
        self.columns.clear();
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

    #[test]
    fn silence_reads_the_floor() {
        let mut s = Spectrogram::new(48_000.0);
        s.take(&[0.0; 48_000]);
        assert!(s.columns().back().unwrap().iter().all(|&v| v == FLOOR_DB));
    }
}
