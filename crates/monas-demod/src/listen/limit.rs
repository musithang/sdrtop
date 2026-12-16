// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What is louder than full scale, turned down instead of cut off.
//!
//! An FM channel with nobody on it is noise several times its rated
//! deviation, and an over-deviated or over-modulated voice goes past full
//! scale too. An output can only cut that off flat, which is heard as a
//! rasp. The limiter hears a little ahead and has the sound already turned
//! down when the peak arrives; what stays inside full scale passes sample
//! for sample.

use std::collections::VecDeque;

/// How far ahead it hears, and so how long it takes to turn down, seconds.
const AHEAD_S: f64 = 0.002;
/// How slowly it comes back up, seconds: slower than the voice's own pitch,
/// which it would otherwise follow and distort.
const RELEASE_S: f64 = 0.1;

pub struct Limiter {
    ahead: usize,
    release: f64,
    /// The sound not yet let out.
    held: VecDeque<[f32; 2]>,
    /// The gains wanted by the peaks still ahead, the least first, each
    /// with the sample it is for.
    wanted: VecDeque<(u64, f64)>,
    now: u64,
    /// How far the gain is under one, before it is smoothed, and the last
    /// of those with their sum: their mean is what the sound gets.
    down: f64,
    recent: VecDeque<f64>,
    sum: f64,
}

impl Limiter {
    /// A limiter for sound at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let ahead = (AHEAD_S * rate_hz).round().max(1.0) as usize;
        Self {
            ahead,
            release: (-1.0 / (RELEASE_S * rate_hz)).exp(),
            held: VecDeque::with_capacity(ahead + 1),
            wanted: VecDeque::new(),
            now: 0,
            down: 0.0,
            recent: VecDeque::from(vec![0.0; ahead + 1]),
            sum: 0.0,
        }
    }

    /// Hold `left` and `right` inside full scale, together. They come out
    /// [`AHEAD_S`] later: the first block is that much shorter.
    pub fn process(&mut self, left: &mut Vec<f32>, right: &mut Vec<f32>) {
        let mut out = 0;
        for k in 0..left.len().min(right.len()) {
            let frame = [left[k], right[k]];
            if let Some(frame) = self.sample(frame) {
                (left[out], right[out]) = (frame[0], frame[1]);
                out += 1;
            }
        }
        left.truncate(out);
        right.truncate(out);
    }

    fn sample(&mut self, frame: [f32; 2]) -> Option<[f32; 2]> {
        let peak = f64::from(frame[0].abs().max(frame[1].abs()));
        if peak > 1.0 {
            let down = 1.0 - 1.0 / peak;
            while self.wanted.back().is_some_and(|w| w.1 <= down) {
                self.wanted.pop_back();
            }
            self.wanted.push_back((self.now, down));
        }
        while self
            .wanted
            .front()
            .is_some_and(|w| w.0 + (self.ahead as u64) < self.now)
        {
            self.wanted.pop_front();
        }
        self.now += 1;
        let wanted = self.wanted.front().map_or(0.0, |w| w.1);
        self.down = (self.down * self.release).max(wanted);
        if self.down < 1e-5 {
            self.down = 0.0;
        }
        self.sum += self.down;
        self.recent.push_back(self.down);
        self.sum -= self.recent.pop_front().unwrap_or(0.0);
        if self.down == 0.0 && self.recent.front() == Some(&0.0) {
            self.sum = 0.0;
        }
        self.held.push_back(frame);
        if self.held.len() <= self.ahead {
            return None;
        }
        let frame = self.held.pop_front()?;
        let gain = (1.0 - self.sum / self.recent.len() as f64) as f32;
        Some(frame.map(|x| x * gain))
    }

    /// Forget the sound so far.
    pub fn reset(&mut self) {
        self.held.clear();
        self.wanted.clear();
        self.recent.iter_mut().for_each(|g| *g = 0.0);
        (self.down, self.sum) = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monas_dsp::testkit::{ragged, sinad_db, Rng};
    use std::f64::consts::TAU;

    const RATE: f64 = 48_000.0;

    fn tone(amplitude: f64, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(RATE * seconds) as usize)
            .map(|k| (amplitude * (TAU * hz * k as f64 / RATE).sin()) as f32)
            .collect()
    }

    fn limited(x: &[f32]) -> Vec<f32> {
        let (mut left, mut right) = (x.to_vec(), x.to_vec());
        Limiter::new(RATE).process(&mut left, &mut right);
        assert_eq!(left, right);
        left
    }

    #[test]
    fn sound_inside_full_scale_passes_untouched() {
        let x = tone(1.0, 440.0, 0.5);
        let y = limited(&x);
        assert_eq!(y, x[..y.len()]);
        // And again once a peak has been let go of.
        let mut burst = tone(3.0, 440.0, 0.1);
        burst.extend(tone(0.9, 440.0, 2.0));
        let y = limited(&burst);
        assert_eq!(y[90_000..], burst[90_000..y.len()]);
    }

    /// Noise at 1.3 RMS, peaks of five times full scale, never leaves it.
    #[test]
    fn nothing_leaves_full_scale() {
        let mut x: Vec<f32> = Rng::new(3)
            .noise(96_000, 2.0 * 1.3 * 1.3)
            .iter()
            .map(|z| z.re)
            .collect();
        x[50_000] = 30.0;
        let peak = limited(&x).iter().fold(0f32, |p, v| p.max(v.abs()));
        assert!((0.9..1.00001).contains(&peak), "{peak}");
    }

    /// A tone at 1.5 of full scale keeps its shape, where cutting it off
    /// leaves 16 dB SINAD.
    #[test]
    fn a_loud_tone_is_turned_down_not_cut_off() {
        for hz in [300.0, 1_000.0] {
            let y = limited(&tone(1.5, hz, 1.0));
            let sinad = sinad_db(&y[9_600..], RATE, hz);
            assert!(sinad > 35.0, "{hz} Hz: {sinad:.1} dB");
        }
    }

    #[test]
    fn blocks_of_any_size_and_a_reset_make_the_same_sound() {
        let x = tone(2.0, 333.0, 0.4);
        let whole = limited(&x);
        let mut limiter = Limiter::new(RATE);
        for _ in 0..2 {
            limiter.reset();
            let (mut at, mut all) = (0, Vec::new());
            for n in ragged(x.len(), 3) {
                let (mut l, mut r) = (x[at..at + n].to_vec(), x[at..at + n].to_vec());
                limiter.process(&mut l, &mut r);
                all.extend(l);
                at += n;
            }
            assert!(all == whole);
        }
    }
}
