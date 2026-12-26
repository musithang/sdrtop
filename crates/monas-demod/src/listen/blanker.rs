// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The noise blanker: the clicks of a power line, a switching supply or a
//! car's ignition cut out of the radio's whole stream, before the channel
//! filter.
//!
//! **Why before.** A click is a few microseconds of everything at once.
//! Across the radio's whole span it stands far over the band's average and
//! is easy to cut out; once the channel filter has narrowed the stream it
//! is smeared over milliseconds of the channel, as loud as the voice, and
//! there is nothing left to cut.
//!
//! **What is a click.** A sample whose power is [`OVER_AVERAGE`] times the
//! stream's average power, followed over [`AVERAGE_S`]: 20 dB over it.
//! Plain noise reaches that once in e^100 samples, never; a voice
//! or a carrier, even one standing over all the rest of the band, peaks
//! some 10 dB over the average its own power makes. The samples cut out do
//! not move the average, so a burst of clicks does not lift the threshold
//! over itself; but anything over it for longer than [`LONGEST_S`] is a
//! signal come on, not a click, and the average jumps to it.
//!
//! **What is cut.** The click, and [`BEFORE_S`] before it and [`AFTER_S`]
//! after it: the radio's own filters have spread it over a few samples
//! either side. They are set to nothing, which the channel filter then
//! hears as a few microseconds of silence.

use num_complex::Complex;

/// A click's power over the stream's average power: 20 dB.
const OVER_AVERAGE: f32 = 100.0;
/// How long the average magnitude is followed over, seconds.
const AVERAGE_S: f64 = 0.02;
/// How much is cut before and after a click, seconds.
const BEFORE_S: f64 = 10e-6;
const AFTER_S: f64 = 20e-6;
/// The longest a click lasts, seconds: anything louder for longer is a
/// signal switching on, and the average jumps to it.
const LONGEST_S: f64 = 100e-6;
/// Samples looked at together while there is no click among them.
const CHUNK: usize = 32;

/// Cuts clicks out of a stream, block after block, and counts what it cut.
pub struct Blanker {
    follow: f32,
    /// What `follow` comes to over a [`CHUNK`].
    follow_chunk: f32,
    average: Option<f32>,
    /// The last [`BEFORE_S`] of the stream, held back so that what came
    /// before a click can be cut too.
    held: Vec<Complex<f32>>,
    before: usize,
    after: usize,
    /// Samples still to cut after the last click.
    cutting: usize,
    /// Click samples in a row, and the most there may be.
    run: usize,
    longest: usize,
    cut: u64,
    seen: u64,
}

impl Blanker {
    /// For a stream at `rate_hz`.
    pub fn new(rate_hz: f64) -> Self {
        let before = (BEFORE_S * rate_hz).ceil() as usize;
        let follow = 1.0 - (-1.0 / (AVERAGE_S * rate_hz)).exp();
        Self {
            follow: follow as f32,
            follow_chunk: (1.0 - (1.0 - follow).powi(CHUNK as i32)) as f32,
            average: None,
            held: vec![Complex::new(0.0, 0.0); before],
            before,
            after: (AFTER_S * rate_hz).ceil() as usize,
            cutting: 0,
            run: 0,
            longest: (LONGEST_S * rate_hz).ceil() as usize,
            cut: 0,
            seen: 0,
        }
    }

    /// `input` with its clicks cut out, into `out`: as many samples as came
    /// in, the stream running [`BEFORE_S`] late.
    pub fn process(&mut self, input: &[Complex<f32>], out: &mut Vec<Complex<f32>>) {
        let held = self.before;
        // The work is the held samples and the block, put where they are
        // given out from.
        let mut work = std::mem::take(out);
        work.clear();
        work.extend_from_slice(&self.held);
        work.extend_from_slice(input);
        let mut c = held;
        while c < work.len() {
            let end = (c + CHUNK).min(work.len());
            // Most of a stream is no click: a stretch with none, and nothing
            // left to cut, moves the average once, by its mean.
            let (mut sum, mut most) = (0f32, 0f32);
            for z in &work[c..end] {
                let p = z.norm_sqr();
                sum += p;
                most = most.max(p);
            }
            let quiet = end - c == CHUNK
                && self.cutting == 0
                && self.average.is_some_and(|a| most <= OVER_AVERAGE * a);
            if quiet {
                if let Some(a) = &mut self.average {
                    *a += self.follow_chunk * (sum / CHUNK as f32 - *a);
                }
                self.run = 0;
            } else {
                for k in c..end {
                    self.one(&mut work, k);
                }
            }
            c = end;
        }
        let given = work.len() - held;
        self.held.clear();
        self.held.extend_from_slice(&work[given..]);
        work.truncate(given);
        *out = work;
        self.seen += given as u64;
    }

    /// One sample, at `c` in the work, judged and cut.
    fn one(&mut self, work: &mut [Complex<f32>], c: usize) {
        const NOTHING: Complex<f32> = Complex::new(0.0, 0.0);
        let held = self.before;
        let p = work[c].norm_sqr();
        let mut click = self.average.is_some_and(|a| p > OVER_AVERAGE * a);
        self.run = if click { self.run + 1 } else { 0 };
        if self.run > self.longest {
            // Too long for a click: a signal has come on.
            self.average = Some(p);
            self.run = 0;
            click = false;
        }
        if click {
            // It, and what is held of the time before it.
            for z in &mut work[c - held..=c] {
                if *z != NOTHING {
                    *z = NOTHING;
                    self.cut += 1;
                }
            }
            self.cutting = self.after;
        } else {
            let a = self.average.get_or_insert(p);
            *a += self.follow * (p - *a);
            if self.cutting > 0 {
                self.cutting -= 1;
                if work[c] != NOTHING {
                    work[c] = NOTHING;
                    self.cut += 1;
                }
            }
        }
    }

    /// The share of the samples given out that were cut, since the last
    /// call; None before any were given out.
    pub fn take_share(&mut self) -> Option<f64> {
        let share = (self.seen > 0).then_some(self.cut as f64 / self.seen as f64);
        self.cut = 0;
        self.seen = 0;
        share
    }

    /// Forget the stream so far.
    pub fn reset(&mut self) {
        self.average = None;
        self.held.clear();
        self.held.resize(self.before, Complex::new(0.0, 0.0));
        self.cutting = 0;
        self.run = 0;
        self.cut = 0;
        self.seen = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f64 = 768_000.0;

    fn noise(n: usize) -> Vec<Complex<f32>> {
        monas_dsp::testkit::Rng::new(9).noise(n, 1e-6)
    }

    /// Clicks 100 times a second, each three samples 40 dB over the noise.
    fn clicks(x: &mut [Complex<f32>]) -> Vec<usize> {
        let every = (RATE / 100.0) as usize;
        let mut at = Vec::new();
        for start in (every / 2..x.len()).step_by(every) {
            for k in start..(start + 3).min(x.len()) {
                x[k] += Complex::new(0.1, -0.05);
            }
            at.push(start);
        }
        at
    }

    #[test]
    fn plain_noise_is_never_cut() {
        let x = noise(RATE as usize);
        let mut b = Blanker::new(RATE);
        let mut out = Vec::new();
        b.process(&x, &mut out);
        assert_eq!(b.take_share(), Some(0.0));
    }

    /// A carrier 40 dB over the noise, which makes most of the average,
    /// is never cut either.
    #[test]
    fn a_strong_carrier_is_never_cut() {
        let mut x = noise(RATE as usize);
        for (n, z) in x.iter_mut().enumerate() {
            *z += Complex::from_polar(0.1, (TAU * 37_000.0 * n as f64 / RATE) as f32);
        }
        let mut b = Blanker::new(RATE);
        let mut out = Vec::new();
        b.process(&x, &mut out);
        assert_eq!(b.take_share(), Some(0.0));
    }

    /// A carrier 40 dB over the noise switching on is cut for no longer
    /// than a click may last, then heard.
    #[test]
    fn a_carrier_coming_on_is_not_cut_for_long() {
        let mut x = noise(RATE as usize);
        let on = x.len() / 2;
        for (n, z) in x.iter_mut().enumerate().skip(on) {
            *z += Complex::from_polar(0.1, (TAU * 37_000.0 * n as f64 / RATE) as f32);
        }
        let mut b = Blanker::new(RATE);
        let mut out = Vec::new();
        b.process(&x, &mut out);
        let cut = out[b.before..].iter().filter(|z| z.norm() == 0.0).count();
        assert!(cut <= b.longest + b.before + b.after, "{cut}");
        assert!(out[on + 1_000..].iter().all(|z| z.norm() > 0.0));
    }

    /// What it costs, a second of a 10 MS/s stream; run by hand with
    /// `--release --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_second_of_ten_megasamples_costs_this_much() {
        let rate = 10e6;
        let x = monas_dsp::testkit::Rng::new(1).noise(rate as usize, 1e-6);
        let mut b = Blanker::new(rate);
        let mut out = Vec::with_capacity(x.len());
        let start = std::time::Instant::now();
        for block in x.chunks(65_536) {
            b.process(block, &mut out);
        }
        eprintln!("{:.1} % of one core", 100.0 * start.elapsed().as_secs_f64());
    }

    /// Every click is cut, with the time around it, and nothing else: the
    /// share cut is the clicks' and their guards', and the noise between
    /// comes out as it went in, a little late.
    #[test]
    fn every_click_is_cut_and_nothing_else() {
        let mut x = noise(RATE as usize);
        let at = clicks(&mut x);
        let mut b = Blanker::new(RATE);
        let mut out = Vec::new();
        b.process(&x, &mut out);
        let late = b.before;
        for &k in &at {
            for j in k.saturating_sub(late)..k + 3 + b.after {
                if let Some(z) = out.get(j + late) {
                    assert_eq!(*z, Complex::new(0.0, 0.0), "click at {k}, sample {j}");
                }
            }
        }
        let share = b.take_share().unwrap();
        let each = (late + 3 + b.after) as f64;
        let expected = at.len() as f64 * each / out.len() as f64;
        assert!(
            (share - expected).abs() < 0.2 * expected,
            "{share} {expected}"
        );
        // Between clicks, the stream as it was.
        let quiet = at[1] - 100;
        assert_eq!(out[quiet + late], x[quiet]);
    }
}
