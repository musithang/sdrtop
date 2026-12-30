// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The block code of a ring call: 21 bits, ten check bits, and one that makes
//! the number of ones even.
//!
//! A word is a `u32` with the first bit in bit 31. The check bits are the
//! remainder of the first 31 by `x^10 + x^7 + x^5 + x^4 + x^2 + x + 1`. Any
//! two words differ in six places or more.
//!
//! **Read softly.** The usual receiver decides each bit and then repairs up to
//! two. [`Map`] never decides: it takes how sure each bit is and gives back how
//! sure it is once every word of the code has been weighed, exactly. It walks
//! the 32 bits keeping, for each of the 2048 values the checks can have so
//! far, how likely it is; only the paths that end with every check met count.

use std::sync::OnceLock;

const GENERATOR: u32 = 0b100_1011_0111;
const STATES: usize = 1 << 11;
/// How sure a bit may be going in (natural log of the odds). Two bits this
/// sure and both wrong still leave the right word a weight a 32-bit number
/// holds.
pub(crate) const SUREST: f32 = 16.0;
/// How sure a bit may come out.
const SETTLED: f32 = 40.0;

/// The ten check bits for the first 31 bits of a word (bit 30 is the first).
const fn remainder(block: u32) -> u32 {
    let mut r = block & 0x7FFF_FFFF;
    let mut bit = 30;
    while bit >= 10 {
        if r & (1 << bit) != 0 {
            r ^= GENERATOR << (bit - 10);
        }
        bit -= 1;
    }
    r
}

/// The word for 21 bits of information.
pub fn encode(info: u32) -> u32 {
    let block = (info & 0x1F_FFFF) << 10;
    let block = block | remainder(block);
    (block << 1) | (block.count_ones() & 1)
}

/// Whether every check of `word` is met.
pub fn is_word(word: u32) -> bool {
    remainder(word >> 1) == 0 && word.count_ones().is_multiple_of(2)
}

/// The information of a word.
pub fn info(word: u32) -> u32 {
    word >> 11
}

/// What bit `i` (0 is the first) does to the eleven checks when it is one.
const CHECKS: [usize; 32] = {
    let mut c = [STATES / 2; 32];
    let mut i = 0;
    while i < 31 {
        c[i] = (STATES / 2) | remainder(1 << (30 - i)) as usize;
        i += 1;
    }
    c
};

/// Bits whose checks are independent of each other, at the start.
const OPEN: usize = 11;
/// From this bit on, each bit settles a check of its own.
const CLOSE: usize = 21;

/// The checks as they stand once the first eleven bits are known, by those
/// bits (bit 0 of the index is the first).
fn opened() -> &'static [u16; STATES] {
    static T: OnceLock<[u16; STATES]> = OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|s| {
            (0..OPEN)
                .filter(|i| s >> i & 1 == 1)
                .fold(0, |c, i| c ^ CHECKS[i] as u16)
        })
    })
}

/// The exact bit-by-bit reading of a word, and the room it needs.
///
/// Not every state can be where it is at every bit: after `i` bits only `2^i`
/// have been reached, and near the end only those whose open checks the bits
/// left can still meet. The first eleven bits are therefore walked by the bits
/// themselves, and the last eleven over the states that can still end well:
/// under half the work, and the same answer.
pub struct Map {
    /// `ahead[i][s]`: how likely the checks stand at `s` before bit `i`.
    ahead: Vec<[f32; STATES]>,
}

impl Default for Map {
    fn default() -> Self {
        Self {
            ahead: vec![[0.0; STATES]; 32],
        }
    }
}

fn even(v: &mut [f32]) {
    let most = v.iter().fold(0f32, |a, b| if *b > a { *b } else { a });
    let scale = 1.0 / most.max(f32::MIN_POSITIVE);
    v.iter_mut().for_each(|v| *v *= scale);
}

/// One bit's step in the middle: each state from itself (a zero) or from the
/// state the bit turns into it (a one).
fn step(from: &[f32; STATES], to: &mut [f32; STATES], turn: usize, zero: f32, one: f32) {
    let (block, lane) = (turn >> 3, turn & 7);
    let (rows, _) = from.as_chunks::<8>();
    let (out, _) = to.as_chunks_mut::<8>();
    for (k, out) in out.iter_mut().enumerate() {
        let (same, other) = (&rows[k], &rows[k ^ block]);
        for j in 0..8 {
            out[j] = same[j] * zero + other[j ^ lane] * one;
        }
    }
    even(to);
}

/// The two halves of the states, by whether the number of ones is odd, as far
/// as `open` of their checks go.
fn halves(v: &[f32; STATES], open: usize) -> (&[f32], &[f32]) {
    let (a, b) = v.split_at(STATES / 2);
    (&a[..open], &b[..open])
}

impl Map {
    /// `odds[i]` is the log of how much likelier bit `i` is a zero than a one,
    /// going in from the signal alone, coming out with the code's word on it.
    pub fn run(&mut self, odds: &mut [f32; 32]) {
        let p = odds.map(|l| {
            let one = 1.0 / (1.0 + l.clamp(-SUREST, SUREST).exp());
            (1.0 - one, one)
        });
        self.ahead[0][0] = 1.0;
        for i in 0..OPEN - 1 {
            let (a, b) = self.ahead.split_at_mut(i + 1);
            let n = 1 << i;
            for s in 0..n {
                b[0][s] = a[i][s] * p[i].0;
                b[0][s + n] = a[i][s] * p[i].1;
            }
            even(&mut b[0][..2 * n]);
        }
        {
            // The eleventh bit, and over to counting by checks.
            let (a, b) = self.ahead.split_at_mut(OPEN);
            let (from, n) = (&a[OPEN - 1], STATES / 2);
            for s in 0..n {
                b[0][opened()[s] as usize] = from[s] * p[OPEN - 1].0;
                b[0][opened()[s + n] as usize] = from[s] * p[OPEN - 1].1;
            }
            even(&mut b[0]);
        }
        for i in OPEN..31 {
            let (a, b) = self.ahead.split_at_mut(i + 1);
            if i < CLOSE {
                step(&a[i], &mut b[0], CHECKS[i], p[i].0, p[i].1);
                continue;
            }
            // The bit's own check: a state that has it open needs a one.
            let n = 1 << (30 - i);
            let (even_from, odd_from) = halves(&a[i], 2 * n);
            let (even_to, odd_to) = b[0].split_at_mut(STATES / 2);
            for s in 0..n {
                even_to[s] = even_from[s] * p[i].0 + odd_from[s + n] * p[i].1;
                odd_to[s] = odd_from[s] * p[i].0 + even_from[s + n] * p[i].1;
            }
            // Both halves on one scale, by the larger of them: either can be
            // empty.
            let most = even_to[..n]
                .iter()
                .chain(&odd_to[..n])
                .fold(0f32, |a, b| a.max(*b));
            let scale = 1.0 / most.max(f32::MIN_POSITIVE);
            even_to[..n].iter_mut().for_each(|v| *v *= scale);
            odd_to[..n].iter_mut().for_each(|v| *v *= scale);
        }
        let mut back = [0f32; STATES];
        back[0] = 1.0;
        let mut next = [0f32; STATES];
        for i in (0..32).rev() {
            let (mut zero, mut one) = (0f32, 0f32);
            let ahead = &self.ahead[i];
            if i == 31 {
                zero = ahead[0];
                one = ahead[STATES / 2];
                next[0] = p[i].0;
                next[STATES / 2] = p[i].1;
            } else if i >= CLOSE {
                let n = 1 << (30 - i);
                let (even_a, odd_a) = halves(ahead, 2 * n);
                let (even_b, odd_b) = halves(&back, n);
                let (even_n, odd_n) = next.split_at_mut(STATES / 2);
                for s in 0..n {
                    zero += even_a[s] * even_b[s] + odd_a[s] * odd_b[s];
                    one += even_a[s + n] * odd_b[s] + odd_a[s + n] * even_b[s];
                    even_n[s] = even_b[s] * p[i].0;
                    odd_n[s] = odd_b[s] * p[i].0;
                    even_n[s + n] = odd_b[s] * p[i].1;
                    odd_n[s + n] = even_b[s] * p[i].1;
                }
            } else if i >= OPEN {
                let turn = CHECKS[i];
                let (mut z, mut o) = ([0f32; 8], [0f32; 8]);
                let (rows, _) = back.as_chunks::<8>();
                for (k, a) in ahead.as_chunks::<8>().0.iter().enumerate() {
                    let (same, other) = (&rows[k], &rows[k ^ (turn >> 3)]);
                    for j in 0..8 {
                        z[j] += a[j] * same[j];
                        o[j] += a[j] * other[j ^ (turn & 7)];
                    }
                }
                zero = z.iter().sum();
                one = o.iter().sum();
                step(&back, &mut next, turn, p[i].0, p[i].1);
            } else {
                if i == OPEN - 1 {
                    // Back to counting by the first bits.
                    let by_checks = back;
                    for (s, c) in opened().iter().enumerate() {
                        back[s] = by_checks[*c as usize];
                    }
                }
                let n = 1 << i;
                for s in 0..n {
                    zero += ahead[s] * back[s];
                    one += ahead[s] * back[s + n];
                    next[s] = back[s] * p[i].0 + back[s + n] * p[i].1;
                }
                even(&mut next[..n]);
            }
            let own = odds[i].clamp(-SUREST, SUREST);
            let code = (zero.max(f32::MIN_POSITIVE) / one.max(f32::MIN_POSITIVE)).ln();
            odds[i] = (own + code).clamp(-SETTLED, SETTLED);
            std::mem::swap(&mut back, &mut next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monas_dsp::testkit::Rng;

    #[test]
    fn any_two_words_differ_in_six_places_or_more() {
        let least = (1..1u32 << 21).map(|i| encode(i).count_ones()).min();
        assert_eq!(least, Some(6));
        assert!((0..1u32 << 21).step_by(977).all(|i| is_word(encode(i))));
        assert_eq!(info(encode(0x15_1234)), 0x15_1234);
        assert!(!is_word(encode(0x15_1234) ^ 0b101));
    }

    /// Against the definition: every one of the two million words weighed.
    #[test]
    fn the_soft_reading_agrees_with_weighing_every_word() {
        let mut rng = Rng::new(7);
        let mut map = Map::default();
        for _ in 0..3 {
            let sent = encode(rng.next_u64() as u32 & 0x1F_FFFF);
            let odds: [f32; 32] = std::array::from_fn(|i| {
                let sign = if sent >> (31 - i) & 1 == 0 { 1.0 } else { -1.0 };
                (2.0 * sign + 2.0 * rng.normal_pair().0) as f32
            });
            let mut sum = [[0f64; 2]; 32];
            for i in 0..1u32 << 21 {
                let w = encode(i);
                let mut score = 0f64;
                for (b, l) in odds.iter().enumerate() {
                    if w >> (31 - b) & 1 == 1 {
                        score -= *l as f64;
                    }
                }
                let weight = score.exp();
                for (b, s) in sum.iter_mut().enumerate() {
                    s[(w >> (31 - b) & 1) as usize] += weight;
                }
            }
            let mut got = odds;
            map.run(&mut got);
            for (g, s) in got.iter().zip(&sum) {
                let want = (s[0] / s[1]).ln();
                assert!((*g as f64 - want).abs() < 2e-3 * want.abs().max(1.0));
            }
        }
    }

    /// However sure the bits going in, the answer is a number and the word.
    #[test]
    fn sure_bits_come_back_as_the_same_word() {
        let mut rng = Rng::new(8);
        let mut map = Map::default();
        for i in 0..3000 {
            let sent = encode(rng.next_u64() as u32 & 0x1F_FFFF);
            let sure = [5.0, 18.0, 40.0, 1e4][i % 4];
            let mut odds: [f32; 32] = std::array::from_fn(|i| {
                let v = sure * (0.5 + rng.unit() as f32);
                if sent >> (31 - i) & 1 == 0 {
                    v
                } else {
                    -v
                }
            });
            // One of them wrong, and as sure as the rest.
            let struck = i % 32;
            odds[struck] = -odds[struck].signum() * sure.min(18.0);
            map.run(&mut odds);
            let got = odds.iter().fold(0u32, |w, l| w << 1 | (*l < 0.0) as u32);
            assert!(odds.iter().all(|l| l.is_finite()), "{sure} {odds:?}");
            assert_eq!(got, sent, "{sure}");
        }
    }
}
