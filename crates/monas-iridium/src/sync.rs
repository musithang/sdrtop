// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A burst, once a tone says roughly where one is: its symbols, and where in
//! time, in frequency and in level it stands.
//!
//! The tone and the word are 76 symbols whose every phase is known, so they
//! are added up as one. That finds a burst well under the level its call can
//! be read at. After that the call's own symbols join in, as far as they are
//! believed ([`Measure`]).

use std::f64::consts::TAU;
use std::sync::OnceLock;

use num_complex::Complex;

use crate::decode::{head, Measure, Symbols};
use crate::{HEAD, SAMPLES_PER_SYMBOL as SPS, TONE};

/// Symbols the shaping filter reaches to each side.
pub(crate) const REACH: usize = 6;
/// The word must stand in this proportion to the tone: a steady carrier gives
/// 0, a call 1.
const WORD_TO_TONE: f32 = 0.45;
/// The noise on a symbol, against its energy, over which it is not a tone and
/// a word that was found but a likeness of them in something else. No call
/// can be read from half of this on.
const FAINTEST: f32 = 2.0;

/// The root raised cosine, roll-off 0.4, of unit energy, at `t` symbols.
pub(crate) fn rrc(t: f64) -> f64 {
    const A: f64 = 0.4;
    let pi = std::f64::consts::PI;
    let v = if t.abs() < 1e-9 {
        1.0 - A + 4.0 * A / pi
    } else if (t.abs() - 1.0 / (4.0 * A)).abs() < 1e-7 {
        let (s, c) = (pi / (4.0 * A)).sin_cos();
        A / 2f64.sqrt() * ((1.0 + 2.0 / pi) * s + (1.0 - 2.0 / pi) * c)
    } else {
        ((pi * t * (1.0 - A)).sin() + 4.0 * A * t * (pi * t * (1.0 + A)).cos())
            / (pi * t * (1.0 - (4.0 * A * t).powi(2)))
    };
    v / (SPS as f64).sqrt()
}

const TAPS: usize = 2 * REACH * SPS + 1;

fn taps() -> &'static [f32; TAPS] {
    static T: OnceLock<[f32; TAPS]> = OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|i| rrc((i as f64 - (REACH * SPS) as f64) / SPS as f64) as f32)
    })
}

/// `x` with `turns` turns a sample taken off, through the matched filter.
/// Sample `i` of the result is centred on sample `i` of `x`; past the ends of
/// `x` there is nothing.
fn matched(x: &[Complex<f32>], turns: f64) -> Vec<Complex<f32>> {
    let edge = REACH * SPS;
    let mut z = vec![Complex::default(); x.len() + 2 * edge];
    for (i, (z, x)) in z[edge..].iter_mut().zip(x).enumerate() {
        let (s, c) = (-TAU * (turns * i as f64).fract()).sin_cos();
        *z = x * Complex::new(c as f32, s as f32);
    }
    z.windows(TAPS)
        .map(|w| {
            // The filter is symmetric: the two halves share their products.
            let mut sum = w[edge] * taps()[edge];
            for (t, (a, b)) in taps()[..edge].iter().zip(w.iter().zip(w.iter().rev())) {
                sum += (a + b) * t;
            }
            sum
        })
        .collect()
}

pub(crate) struct Burst {
    z: Vec<Complex<f32>>,
    /// Where the first symbol of the tone is centred, in samples of `z`.
    pub at: f64,
    /// Turns a sample taken off before the filter.
    pub coarse: f64,
    /// Turns a symbol still on the samples.
    pub fine: f64,
    /// A symbol's energy at the last measurement, in the samples' power.
    energy: f32,
}

impl Burst {
    /// Look in `x` for a burst whose tone starts within `slack` samples of
    /// `near` and is about `turns` turns a sample away. `None` if the word is
    /// not after the tone.
    pub fn find(x: &[Complex<f32>], turns: f64, near: usize, slack: usize) -> Option<Self> {
        const STEPS: i32 = 6;
        /// Turns a symbol: 40 Hz.
        const STEP: f64 = 0.0016;
        let z = matched(x, turns);
        let known: [Complex<f32>; HEAD] = head(HEAD);
        // The symbols are added in short runs first, inside which the
        // frequency still to be found does nothing.
        const RUN: usize = 4;
        let mut best = (0f32, 0usize, 0f64);
        let from = near.saturating_sub(slack);
        for at in from..=near + slack {
            let mut runs = [Complex::<f32>::default(); HEAD / RUN];
            for (k, s) in known.iter().enumerate() {
                let y = z.get(at + k * SPS).copied().unwrap_or_default();
                runs[k / RUN] += y * s.conj();
            }
            for f in -STEPS..=STEPS {
                let fine = f as f64 * STEP;
                let sum: Complex<f32> = runs
                    .iter()
                    .enumerate()
                    .map(|(r, y)| y * turned(-fine * (r * RUN) as f64))
                    .sum();
                if sum.norm_sqr() > best.0 {
                    best = (sum.norm_sqr(), at, fine);
                }
            }
        }
        let mut burst = Self {
            z,
            at: best.1 as f64,
            coarse: turns,
            fine: best.2,
            energy: 0.0,
        };
        let s = burst.measure(&known);
        let mean = |r: std::ops::Range<usize>| {
            let n = r.len() as f32;
            r.map(|k| s.y[k] * known[k].conj()).sum::<Complex<f32>>() / n
        };
        let (tone, word) = (mean(0..TONE), mean(TONE..HEAD));
        let beside = (word * tone.conj()).re / tone.norm_sqr();
        (beside >= WORD_TO_TONE && s.noise <= FAINTEST).then_some(burst)
    }

    /// The matched filter's output between samples, by the cubic through the
    /// four around it: ten samples a symbol leave nothing for more to do.
    fn between(&self, at: f64) -> Complex<f32> {
        let i = at.floor();
        let u = (at - i) as f32;
        let get = |d: isize| {
            usize::try_from(i as isize + d)
                .ok()
                .and_then(|i| self.z.get(i))
                .copied()
                .unwrap_or_default()
        };
        get(-1) * (-u * (u - 1.0) * (u - 2.0) / 6.0)
            + get(0) * ((u + 1.0) * (u - 1.0) * (u - 2.0) / 2.0)
            + get(1) * (-(u + 1.0) * u * (u - 2.0) / 2.0)
            + get(2) * ((u + 1.0) * u * (u - 1.0) / 6.0)
    }

    fn symbols<const ALL: usize>(&self, at: f64) -> [Complex<f32>; ALL] {
        std::array::from_fn(|k| self.between(at + (k * SPS) as f64))
    }

    pub fn energy(&self) -> f32 {
        self.energy
    }

    /// A symbol's energy over the noise in one hertz, by the tone and word.
    pub fn es_n0_db(&mut self) -> f32 {
        let s: Symbols<HEAD> = self.measure(&head(HEAD));
        -10.0 * s.noise.max(1e-9).log10()
    }

    /// Hertz from the middle of the band.
    pub fn offset_hz(&self) -> f64 {
        self.coarse * crate::RATE_HZ + self.fine * crate::SYMBOL_RATE_HZ
    }
}

/// `e^(2 pi i turns)`.
pub(crate) fn turned(turns: f64) -> Complex<f32> {
    let (s, c) = (TAU * turns).sin_cos();
    Complex::new(c as f32, s as f32)
}

/// The symbols of `y` along what they are believed to be, with `fine` turns a
/// symbol taken off, added up.
pub(crate) fn along<const ALL: usize>(
    y: &[Complex<f32>; ALL],
    believed: &[Complex<f32>; ALL],
    fine: f64,
) -> Complex<f32> {
    let (step, mut turn) = (turned(-fine), Complex::new(1.0f32, 0.0));
    let mut sum = Complex::default();
    for (y, b) in y.iter().zip(believed) {
        sum += y * b.conj() * turn;
        turn *= step;
    }
    sum
}

/// Where a parabola through three values one step apart has its top, in
/// steps, never more than one away.
fn top(a: f32, b: f32, c: f32) -> f64 {
    let bend = a - 2.0 * b + c;
    if bend >= 0.0 {
        return if a > c { -1.0 } else { 1.0 };
    }
    (0.5 * (a - c) / bend).clamp(-1.0, 1.0) as f64
}

/// The frequency that adds the symbols up highest, from `fine`.
pub(crate) fn tune<const ALL: usize>(
    y: &[Complex<f32>; ALL],
    believed: &[Complex<f32>; ALL],
    fine: f64,
) -> f64 {
    let mut fine = fine;
    for step in [0.002, 0.001, 0.0005] {
        let p = [-1.0, 0.0, 1.0].map(|d| along(y, believed, fine + d * step).norm_sqr());
        fine += step * top(p[0], p[1], p[2]);
    }
    fine
}

/// `y` turned and scaled so the known symbols are what they should be, and
/// the noise measured on them.
pub(crate) fn level<const ALL: usize>(
    y: &[Complex<f32>; ALL],
    believed: &[Complex<f32>; ALL],
    fine: f64,
) -> Symbols<ALL> {
    let weight: f32 = believed.iter().map(|b| b.norm_sqr()).sum();
    let gain = along(y, believed, fine) / weight.max(1.0);
    let undo = gain.conj() / gain.norm_sqr().max(f32::MIN_POSITIVE);
    let y: [Complex<f32>; ALL] = std::array::from_fn(|k| y[k] * turned(-fine * k as f64) * undo);
    let off: f32 = (0..HEAD).map(|k| (y[k] - believed[k]).norm_sqr()).sum();
    Symbols {
        y,
        noise: off / (HEAD - 2) as f32,
    }
}

impl<const ALL: usize> Measure<ALL> for Burst {
    fn measure(&mut self, believed: &[Complex<f32>; ALL]) -> Symbols<ALL> {
        let mut y: [Complex<f32>; ALL] = self.symbols(self.at);
        for _ in 0..2 {
            self.fine = tune(&y, believed, self.fine);
            const STEP: f64 = 1.0;
            let p = [-STEP, STEP]
                .map(|d| along(&self.symbols(self.at + d), believed, self.fine).norm_sqr());
            let here = along(&y, believed, self.fine).norm_sqr();
            self.at += STEP * top(p[0], here, p[1]);
            y = self.symbols(self.at);
        }
        let weight: f32 = believed.iter().map(|b| b.norm_sqr()).sum();
        self.energy = (along(&y, believed, self.fine) / weight.max(1.0)).norm_sqr();
        level(&y, believed, self.fine)
    }
}
