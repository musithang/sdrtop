// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The likeliest words of each block, and the three of them that fit the
//! samples best together.
//!
//! Near the lowest level the two halves of the decoder can go round without
//! settling, with the right words close by. So the words around what they
//! believe are listed and every choice of three is held against the samples
//! themselves, which is the one measure that is not an approximation.
//!
//! It is also what says how far a call is to be believed: not whether its
//! checks are met, which the nearest wrong call meets as well, but how much
//! better it fits than that one does.

use num_complex::Complex;

use crate::code::encode;
use crate::decode::turns;
use crate::sync::{along, tune};
use crate::{ALL, CALL, HEAD, WORD};

/// The `keep` words nearest to `odds`, 232 at most. The 21 bits that are surest and
/// independent fix a word; it, and those with one or two of the 21 turned
/// over, are the ones looked at.
pub(crate) fn nearest(odds: &[f32; 32], keep: usize) -> Vec<u32> {
    let mut order: [usize; 32] = std::array::from_fn(|i| i);
    order.sort_unstable_by(|a, b| odds[*b].abs().total_cmp(&odds[*a].abs()));
    let mut rows: [u32; 21] = std::array::from_fn(|i| encode(1 << i));
    let mut fixed = [0usize; 21];
    let mut n = 0;
    for i in order {
        let bit = 1u32 << (31 - i);
        let Some(r) = (n..21).find(|r| rows[*r] & bit != 0) else {
            continue;
        };
        rows.swap(n, r);
        let row = rows[n];
        for (k, other) in rows.iter_mut().enumerate() {
            if k != n && *other & bit != 0 {
                *other ^= row;
            }
        }
        fixed[n] = i;
        n += 1;
        if n == 21 {
            break;
        }
    }
    let first = (0..21)
        .filter(|k| odds[fixed[*k]] < 0.0)
        .fold(0, |w, k| w ^ rows[k]);
    // What a word costs: the odds it goes against.
    let hard = odds.iter().fold(0u32, |w, l| w << 1 | (*l < 0.0) as u32);
    let cost = |w: u32| {
        let mut off = w ^ hard;
        let mut sum = 0.0;
        while off != 0 {
            let i = off.leading_zeros();
            sum += odds[i as usize].abs();
            off &= !(1 << (31 - i));
        }
        sum
    };
    let mut all = Vec::with_capacity(232);
    all.push((cost(first), first));
    for a in 0..21 {
        let w = first ^ rows[a];
        all.push((cost(w), w));
        for row in &rows[a + 1..] {
            all.push((cost(w ^ row), w ^ row));
        }
    }
    all.select_nth_unstable_by(keep - 1, |a, b| a.0.total_cmp(&b.0));
    all.truncate(keep);
    all.iter().map(|a| a.1).collect()
}

/// The calls tried against the samples, as far as they count.
pub(crate) struct Tried<'a> {
    y: &'a [Complex<f32>; ALL],
    /// What turns a difference of scores into odds.
    sharp: f32,
    top: f32,
    /// Those not far under the best, some of them more than once.
    found: Vec<(f32, [u32; 3])>,
}

/// A choice this far under the best (natural log of the odds) is dropped. Wide,
/// because the phase the scores stand on is itself only measured.
const FAR: f32 = 14.0;
/// Choices given their own phase and frequency before one is taken.
const WEIGHED: usize = 48;

impl<'a> Tried<'a> {
    pub fn new(y: &'a [Complex<f32>; ALL], noise: f32) -> Self {
        Self {
            y,
            sharp: 2.0 / noise.max(1e-3),
            top: f32::MIN,
            found: Vec::new(),
        }
    }

    /// Hold every choice of three from `lists` against the samples.
    pub fn all_of(&mut self, lists: &[Vec<u32>; 3]) {
        // What each word adds to the phase of every symbol.
        let adds = [0, 1, 2].map(|b: usize| {
            lists[b]
                .iter()
                .map(|w| {
                    let mut words = [0; 3];
                    words[b] = *w;
                    let mut at = 0;
                    turns(words).map(|t| {
                        at = (at + t) & 3;
                        at
                    })
                })
                .collect::<Vec<[u8; CALL]>>()
        });
        let along: [[f32; 4]; CALL] = std::array::from_fn(|k| {
            let y = self.y[HEAD + k];
            [y.re, y.im, -y.re, -y.im]
        });
        let far = FAR / self.sharp;
        for (a, first) in lists[0].iter().zip(&adds[0]) {
            for (b, second) in lists[1].iter().zip(&adds[1]) {
                let turned: [[f32; 4]; CALL] = std::array::from_fn(|k| {
                    let s = (WORD[WORD.len() - 1] + first[k] + second[k]) as usize;
                    std::array::from_fn(|t| along[k][(s + t) & 3])
                });
                for (c, third) in lists[2].iter().zip(&adds[2]) {
                    let score: f32 = turned
                        .iter()
                        .zip(third)
                        .map(|(v, t)| v[(*t & 3) as usize])
                        .sum();
                    if score > self.top - far {
                        self.top = self.top.max(score);
                        self.found.push((score, [*a, *b, *c]));
                    }
                }
            }
        }
        let floor = self.top - far;
        self.found.retain(|f| f.0 > floor);
    }

    /// The call that fits best, and how likely it is that another of those
    /// tried was the one sent. Each is given the frequency and phase that suit
    /// it best, the tone and word with it: a wrong call must not win by a
    /// phase it bent itself.
    pub fn best(mut self) -> Option<([u32; 3], f32)> {
        self.found.sort_unstable_by_key(|f| f.1);
        self.found.dedup_by_key(|f| f.1);
        self.found.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.found.truncate(WEIGHED);
        for f in &mut self.found {
            let sent = crate::decode::whole(f.1);
            let fine = tune(self.y, &sent, 0.0);
            f.0 = along(self.y, &sent, fine).norm();
        }
        let best = self.found.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        let all: f32 = self
            .found
            .iter()
            .map(|f| ((f.0 - best.0) * self.sharp).exp())
            .sum();
        Some((best.1, 1.0 - 1.0 / all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::is_word;
    use crate::decode::{path, quarter};

    #[test]
    fn the_nearest_words_are_words_and_the_right_one_is_among_them() {
        let sent = encode(0x0A_BCDE);
        // Three bits wrong, more than a repair can mend, and little sure of.
        let odds: [f32; 32] = std::array::from_fn(|i| {
            let v = if sent >> (31 - i) & 1 == 1 { -4.0 } else { 4.0 };
            if [3, 11, 27].contains(&i) {
                -0.3 * v
            } else {
                v
            }
        });
        let near = nearest(&odds, 16);
        assert!(near.len() == 16 && near.iter().all(|w| is_word(*w)));
        assert!(near.contains(&sent));
    }

    /// Two calls that fit equally well leave it at even chances.
    #[test]
    fn a_call_is_doubted_when_another_fits_as_well() {
        let (a, b) = (encode(5), encode(6));
        let (p, q) = (path([a; 3]), path([b, a, a]));
        let mut y = crate::decode::head();
        for k in 0..CALL {
            y[HEAD + k] = (quarter(p[k]) + quarter(q[k])) * 0.5;
        }
        let mut tried = Tried::new(&y, 0.1);
        tried.all_of(&[vec![a, b], vec![a, b], vec![a, b]]);
        let (_, doubt) = tried.best().unwrap();
        assert!((doubt - 0.5).abs() < 0.02, "{doubt}");
    }
}
