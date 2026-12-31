// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The likeliest words of each block, and those of them that fit the
//! samples best together.
//!
//! Near the lowest level the two halves of the decoder can go round without
//! settling, with the right words close by. So the words around what they
//! believe are listed and every choice of one from each block is held against the samples
//! themselves, which is the one measure that is not an approximation.
//!
//! It is also what says how far a call is to be believed: not whether its
//! checks are met, which the nearest wrong call meets as well, but how much
//! better it fits than that one does.

use num_complex::Complex;

use crate::code::encode;
use crate::decode::{Layout, START};
use crate::sync::{along, tune};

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

/// The frames tried against the samples, as far as they count.
///
/// Weave by weave: what one weave's words are does to the next only this,
/// that it turns from the phase the first one ended in. So the later ones are
/// tried from all four.
pub(crate) struct Tried<'a, const B: usize, const N: usize, const ALL: usize> {
    layout: &'a Layout<B, N, ALL>,
    y: &'a [Complex<f32>; ALL],
    /// What turns a difference of scores into odds.
    sharp: f32,
    /// By weave, and by the phase it turns from.
    weaves: Vec<[Fits<B>; 4]>,
}

/// The choices of a weave's words that are not far under the best, some of
/// them more than once; the other weaves' words are zero.
struct Fits<const B: usize> {
    top: f32,
    found: Vec<(f32, [u32; B])>,
}

impl<const B: usize> Default for Fits<B> {
    fn default() -> Self {
        Self {
            top: f32::MIN,
            found: Vec::new(),
        }
    }
}

impl<const B: usize> Fits<B> {
    fn add(&mut self, score: f32, words: [u32; B], far: f32) {
        if score > self.top - far {
            self.top = self.top.max(score);
            self.found.push((score, words));
        }
    }

    /// Each once, the best first, and not more than `keep`.
    fn sorted(mut self, keep: usize) -> Vec<(f32, [u32; B])> {
        self.found.sort_unstable_by_key(|f| f.1);
        self.found.dedup_by_key(|f| f.1);
        self.found.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.found.truncate(keep);
        self.found
    }
}

/// The one phase the first weave turns from.
const _: () = assert!(START == 2);
/// A choice this far under the best (natural log of the odds) is dropped. Wide,
/// because the phase the scores stand on is itself only measured.
const FAR: f32 = 14.0;
/// Choices given their own phase and frequency before one is taken.
const WEIGHED: usize = 48;

impl<'a, const B: usize, const N: usize, const ALL: usize> Tried<'a, B, N, ALL> {
    pub fn new(layout: &'a Layout<B, N, ALL>, y: &'a [Complex<f32>; ALL], noise: f32) -> Self {
        Self {
            layout,
            y,
            sharp: 2.0 / noise.max(1e-3),
            weaves: (0..B / layout.by).map(|_| Default::default()).collect(),
        }
    }

    /// Hold every choice of a weave's words from `lists` against the samples.
    pub fn all_of(&mut self, lists: &[Vec<u32>; B]) {
        // What each word adds to the phase of every symbol.
        let adds: [Vec<[u8; N]>; B] = std::array::from_fn(|b| {
            let mut words = [0; B];
            lists[b]
                .iter()
                .map(|w| {
                    words[b] = *w;
                    let mut at = 0;
                    self.layout.turns(words).map(|t| {
                        at = (at + t) & 3;
                        at
                    })
                })
                .collect()
        });
        let along: [[f32; 4]; N] = std::array::from_fn(|k| {
            let y = self.y[ALL - N + k];
            [y.re, y.im, -y.re, -y.im]
        });
        let far = FAR / self.sharp;
        let by = self.layout.by;
        for (weave, fits) in self.weaves.iter_mut().enumerate() {
            let (first, last) = (weave * by, weave * by + by - 1);
            let symbols = 16 * first..16 * (last + 1);
            let from = if weave == 0 { START..START + 1 } else { 0..4 };
            // The last list is gone through for every choice from those
            // before it.
            let before: usize = lists[first..last].iter().map(Vec::len).product();
            for nth in 0..before {
                let mut words = [0; B];
                let mut phase = [0u8; N];
                let mut left = nth;
                for b in (first..last).rev() {
                    let i = left % lists[b].len();
                    left /= lists[b].len();
                    words[b] = lists[b][i];
                    for (p, add) in phase.iter_mut().zip(&adds[b][i]) {
                        *p += add;
                    }
                }
                for start in from.clone() {
                    let turned: [[f32; 4]; N] = std::array::from_fn(|k| {
                        std::array::from_fn(|t| along[k][((phase[k] + start) as usize + t) & 3])
                    });
                    for (w, add) in lists[last].iter().zip(&adds[last]) {
                        let score: f32 = turned[symbols.clone()]
                            .iter()
                            .zip(&add[symbols.clone()])
                            .map(|(v, t)| v[(*t & 3) as usize])
                            .sum();
                        words[last] = *w;
                        fits[start as usize].add(score, words, far);
                    }
                }
            }
            for f in fits {
                let floor = f.top - far;
                f.found.retain(|f| f.0 > floor);
            }
        }
    }

    /// The choices for all the weaves together: each with those of the next
    /// that turn from where it ends.
    fn joined(&mut self) -> Vec<(f32, [u32; B])> {
        let far = FAR / self.sharp;
        let by = self.layout.by;
        let mut weaves = std::mem::take(&mut self.weaves).into_iter();
        let mut whole = weaves
            .next()
            .map(|[_, _, only, _]| only.sorted(WEIGHED))
            .unwrap_or_default();
        for (done, next) in (1..).zip(weaves) {
            let next = next.map(|f| f.sorted(WEIGHED));
            let mut both = Fits::default();
            for (score, words) in &whole {
                let ends = self.layout.path(*words)[16 * by * done - 1];
                for (more, others) in &next[ends as usize] {
                    let words = std::array::from_fn(|b| words[b] | others[b]);
                    both.add(score + more, words, far);
                }
            }
            whole = both.sorted(WEIGHED);
        }
        whole
    }

    /// The frame that fits best, and how likely it is that another of those
    /// tried was the one sent. Each is given the frequency and phase that suit
    /// it best, the tone and word with it: a wrong one must not win by a
    /// phase it bent itself.
    pub fn best(mut self) -> Option<([u32; B], f32)> {
        let mut found = self.joined();
        for f in &mut found {
            let sent = self.layout.whole(f.1);
            let fine = tune(self.y, &sent, 0.0);
            f.0 = along(self.y, &sent, fine).norm();
        }
        let best = found.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        let all: f32 = found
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
    use crate::decode::{quarter, RING};
    use crate::{CALL, HEAD};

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
        let (p, q) = (RING.path([a; 3]), RING.path([b, a, a]));
        let mut y = crate::decode::head(HEAD);
        for k in 0..CALL {
            y[HEAD + k] = (quarter(p[k]) + quarter(q[k])) * 0.5;
        }
        let mut tried = Tried::new(&RING, &y, 0.1);
        tried.all_of(&[vec![a, b], vec![a, b], vec![a, b]]);
        let (_, doubt) = tried.best().unwrap();
        assert!((doubt - 0.5).abs() < 0.02, "{doubt}");
    }
}
