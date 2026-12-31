// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The symbols that carry a frame's words, read together and softly.
//!
//! Two things tie them. Each symbol is sent as a turn from the one before, so
//! the symbols are a path through four phases; and every third symbol of a ring
//! call, counted from the last back, belongs to one word of the block code, or
//! every second one of a broadcast ([`Layout`]). Each half is read
//! exactly, and each tells the other what it learnt and only that, round after
//! round, until the words stand still. After each round the burst itself is
//! measured again ([`Measure`]) with the symbols as far as they are believed.

use num_complex::Complex;

use crate::code::{info, is_word, Map, SUREST};
use crate::list::{nearest, Tried};
use crate::{ALL as RING_ALL, CALL, HEAD, TONE, WORD};

/// Which symbols of a frame carry its `B` words of 32 bits: `N` of them, at
/// the end of the `ALL` that are looked at. Those before them are known.
pub(crate) struct Layout<const B: usize, const N: usize, const ALL: usize> {
    /// The symbol, of the `N`, that carries bits `2j` and `2j + 1` of word `b`.
    symbol: [[u8; 16]; B],
    /// Words woven together: with these alone a word shares its symbols' turns.
    pub by: usize,
    /// Words of each block held against the samples in every combination with
    /// those it is woven with.
    listed: usize,
    /// Look for others near the lowest level even where the words settled.
    /// They can settle on wrong ones so firmly that the right ones are not
    /// among those listed near them, and are then not doubted. A ring call's
    /// place shows that up; a broadcast has nothing in it that would.
    wary: bool,
}

/// A ring call: three words, woven together.
pub(crate) const RING: Layout<3, CALL, RING_ALL> = Layout::woven(3, 16, false);
/// The symbols of a broadcast's four words.
pub(crate) const TOLD: usize = 64;
/// The symbols that say of what kind a broadcast is. Of the one kind that is
/// read they are no turn at all, so they lengthen what is known beforehand.
pub(crate) const KIND: usize = 3;
/// The symbols of a broadcast that are looked at.
pub(crate) const BROADCAST_ALL: usize = HEAD + KIND + TOLD;
/// A broadcast: two words woven together, and two more after them.
pub(crate) const BROADCAST: Layout<4, TOLD, BROADCAST_ALL> = Layout::woven(2, 32, true);

impl<const B: usize, const N: usize, const ALL: usize> Layout<B, N, ALL> {
    /// The symbols known beforehand.
    pub const KNOWN: usize = ALL - N;

    /// Words woven `by` together, group after group, each group's from its
    /// last symbol back.
    const fn woven(by: usize, listed: usize, wary: bool) -> Self {
        assert!(N == 16 * B && B.is_multiple_of(by));
        let mut symbol = [[0; 16]; B];
        let mut b = 0;
        while b < B {
            let mut j = 0;
            while j < 16 {
                symbol[b][j] = (16 * by * (b / by + 1) - 1 - b % by - by * j) as u8;
                j += 1;
            }
            b += 1;
        }
        Self {
            symbol,
            by,
            listed,
            wary,
        }
    }

    pub fn place(&self, b: usize, j: usize) -> usize {
        self.symbol[b][j] as usize
    }

    /// The turns of the words.
    pub fn turns(&self, words: [u32; B]) -> [u8; N] {
        let mut out = [0; N];
        for (b, w) in words.iter().enumerate() {
            for j in 0..16 {
                let bit = |i: usize| w >> (31 - i) & 1 == 1;
                out[self.place(b, j)] = (0..4)
                    .find(|t| bits_of(*t) == [bit(2 * j), bit(2 * j + 1)])
                    .unwrap_or(0);
            }
        }
        out
    }

    /// The absolute symbols of the words, after what is known.
    pub fn path(&self, words: [u32; B]) -> [u8; N] {
        let mut at = START;
        self.turns(words).map(|t| {
            at = (at + t) & 3;
            at
        })
    }

    /// All the symbols of a burst that carries `words`.
    pub fn whole(&self, words: [u32; B]) -> [Complex<f32>; ALL] {
        let mut sent = head(Self::KNOWN);
        for (s, p) in sent[Self::KNOWN..].iter_mut().zip(self.path(words)) {
            *s = quarter(p);
        }
        sent
    }
}

/// The phase the first word's symbols turn from: the opening's last.
pub(crate) const START: u8 = WORD[WORD.len() - 1];

/// The burst's symbols, scaled and turned so a symbol of `s` quarter turns is
/// near `i^s`, and the noise power on each in the same scale.
#[derive(Clone)]
pub(crate) struct Symbols<const ALL: usize> {
    pub y: [Complex<f32>; ALL],
    pub noise: f32,
}

/// Something that can measure the burst given what its symbols are believed
/// to be: zero where nothing is known, `i^s` where it is sure.
pub(crate) trait Measure<const ALL: usize> {
    fn measure(&mut self, believed: &[Complex<f32>; ALL]) -> Symbols<ALL>;
}

/// Rounds before a call that does not settle is searched for instead.
const ROUNDS: u32 = 6;
/// Words of each block held as certain in the search. Twice as many find
/// nothing more that was measurable.
const HELD: usize = 64;
/// Words of the other blocks tried beside a held one.
const BESIDE: usize = 4;
/// Times the search is made again on a better measurement.
const AGAIN: usize = 1;
/// How likely it is that a symbol is hit by something the noise does not
/// tell of: a click, another transmitter. Without it one such symbol in a
/// clean call stands against the whole code and wins.
const STRUCK: f64 = 1e-5;
/// The least noise a symbol is held to have when it is judged whether the
/// symbols are the ones read, so that one struck symbol does not refuse a clean call.
const LEAST: f32 = 0.08;
/// The odds of a bit that is held as certain (natural log).
const CERTAIN: f32 = 40.0;
/// The noise on a symbol, against its energy, at which a call that does not
/// settle is searched for. With more (0 dB) nobody could read it. With less
/// (7 dB) a call always settles, and what does not is something else.
const SEARCHED: std::ops::RangeInclusive<f32> = 0.2..=1.0;

pub(crate) struct Decoded<const B: usize, const ALL: usize> {
    pub blocks: [u32; B],
    /// Rounds until it settled; `None` if it was found by the search.
    pub rounds: Option<u32>,
    /// Of the words' bits, how many a plain decision would have got wrong.
    pub repaired: u32,
    /// The noise on the call's symbols over that on the tone and word: 1 when
    /// the symbols are the ones read.
    pub spread: f32,
    /// How likely it is that another of the calls tried was the one sent.
    pub doubt: f32,
    /// The last measurement.
    pub symbols: Symbols<ALL>,
    /// All the symbols, as read.
    pub sent: [Complex<f32>; ALL],
}

pub(crate) fn quarter(s: u8) -> Complex<f32> {
    match s & 3 {
        0 => Complex::new(1.0, 0.0),
        1 => Complex::new(0.0, 1.0),
        2 => Complex::new(-1.0, 0.0),
        _ => Complex::new(0.0, -1.0),
    }
}

/// The known opening, `known` symbols of it, and nothing after it.
pub(crate) fn head<const ALL: usize>(known: usize) -> [Complex<f32>; ALL] {
    std::array::from_fn(|k| match k {
        k if k < TONE => quarter(0),
        k if k < HEAD => quarter(WORD[k - TONE]),
        k if k < known => quarter(START),
        _ => Complex::default(),
    })
}

/// The two bits a turn stands for, in the order the words take them.
pub(crate) fn bits_of(turn: u8) -> [bool; 2] {
    [turn == 1 || turn == 2, turn >= 2]
}

/// The four phases read as one path. `told[k]` is the log odds of symbol
/// `k`'s two bits from the block code; `learnt` gets what the path adds, and
/// `believed` the mean of each symbol.
fn walk<const N: usize, const ALL: usize>(
    s: &Symbols<ALL>,
    told: &[[f32; 2]; N],
    learnt: &mut [[f32; 2]; N],
    believed: &mut [Complex<f32>; ALL],
) {
    let known = ALL - N;
    let seen: [[f64; 4]; N] = std::array::from_fn(|k| {
        let y = s.y[known + k];
        let score =
            [y.re, y.im, -y.re, -y.im].map(|along| 2.0 * along as f64 / s.noise.max(1e-3) as f64);
        let most = score.iter().fold(f64::MIN, |a, b| a.max(*b));
        score.map(|v| (v - most).exp() + STRUCK)
    });
    let bit: [[[f64; 2]; 2]; N] = std::array::from_fn(|k| {
        told[k].map(|l| {
            let one = 1.0 / (1.0 + (l as f64).exp());
            [1.0 - one, one]
        })
    });
    let turn = |k: usize, t: usize| {
        let [a, b] = bits_of(t as u8);
        bit[k][0][a as usize] * bit[k][1][b as usize]
    };
    let norm = |v: [f64; 4]| {
        let sum = v.iter().sum::<f64>().max(1e-300);
        v.map(|x| x / sum)
    };
    // Where the path stands before each symbol, and after the last.
    let mut fore = [[0f64; 4]; N];
    let mut at = [0f64; 4];
    at[START as usize] = 1.0;
    for k in 0..N {
        fore[k] = at;
        at = norm(std::array::from_fn(|to| {
            seen[k][to]
                * (0..4)
                    .map(|t| fore[k][(to + 4 - t) & 3] * turn(k, t))
                    .sum::<f64>()
        }));
    }
    let mut back = [1f64; 4];
    for k in (0..N).rev() {
        let here = norm(std::array::from_fn(|p| at[p] * back[p]));
        at = fore[k];
        believed[known + k] = Complex::new((here[0] - here[2]) as f32, (here[1] - here[3]) as f32);
        // How likely each turn is by the path alone.
        let by_path: [f64; 4] = std::array::from_fn(|t| {
            (0..4)
                .map(|from| {
                    let to = (from + t) & 3;
                    fore[k][from] * seen[k][to] * back[to]
                })
                .sum()
        });
        for which in 0..2 {
            let mut sum = [1e-30f64; 2];
            for (t, p) in by_path.iter().enumerate() {
                let bits = bits_of(t as u8);
                sum[bits[which] as usize] += p * bit[k][1 - which][bits[1 - which] as usize];
            }
            // Kept under what the block code can add to: a bit surer than its
            // limit would come back as a bit argued against.
            learnt[k][which] = ((sum[0] / sum[1]).ln() as f32).clamp(-SUREST, SUREST);
        }
        back = norm(std::array::from_fn(|from| {
            (0..4)
                .map(|t| {
                    let to = (from + t) & 3;
                    turn(k, t) * seen[k][to] * back[to]
                })
                .sum()
        }));
    }
}

/// One word read by the block code: `learnt` in, what the code adds out to
/// `told`, and the two together returned.
fn check<const B: usize, const N: usize, const ALL: usize>(
    layout: &Layout<B, N, ALL>,
    map: &mut Map,
    b: usize,
    learnt: &[[f32; 2]; N],
    told: &mut [[f32; 2]; N],
) -> [f32; 32] {
    let own: [f32; 32] = std::array::from_fn(|i| learnt[layout.place(b, i / 2)][i % 2]);
    let mut odds = own;
    map.run(&mut odds);
    for i in 0..32 {
        told[layout.place(b, i / 2)][i % 2] = odds[i] - own[i];
    }
    odds
}

/// Read the frame, or give up. What comes back meets every check of the code;
/// whether it is to be believed is the caller's to judge.
pub(crate) fn decode<const B: usize, const N: usize, const ALL: usize>(
    layout: &Layout<B, N, ALL>,
    map: &mut Map,
    burst: &mut impl Measure<ALL>,
) -> Option<Decoded<B, ALL>> {
    let mut believed = head(ALL - N);
    let mut told = [[0f32; 2]; N];
    let mut learnt = [[0f32; 2]; N];
    let mut last = [0u32; B];
    for round in 1.. {
        let symbols = burst.measure(&believed);
        walk(&symbols, &told, &mut learnt, &mut believed);
        let odds: [[f32; 32]; B] =
            std::array::from_fn(|b| check(layout, map, b, &learnt, &mut told));
        let words = odds.map(|o| o.iter().fold(0u32, |w, l| w << 1 | (*l < 0.0) as u32));
        let settled = words == last && words.iter().all(|w| is_word(*w));
        last = words;
        if !settled && round < ROUNDS {
            continue;
        }
        if !settled && !SEARCHED.contains(&symbols.noise) {
            return None;
        }
        let lists = odds.map(|o| nearest(&o, layout.listed));
        let mut tried = Tried::new(layout, &symbols.y, symbols.noise);
        tried.all_of(&lists);
        if settled && layout.wary && SEARCHED.contains(&symbols.noise) {
            // Read once more with nothing taken from the words, whose
            // certainty is by now their own echo.
            told = [[0.0; 2]; N];
            walk(&symbols, &told, &mut learnt, &mut believed);
            tried.all_of(&std::array::from_fn(|b| {
                nearest(
                    &check(layout, map, b, &learnt, &mut told),
                    2 * layout.listed,
                )
            }));
        }
        if !settled {
            hold_one(layout, map, &symbols, &odds, &mut tried);
        }
        let (mut words, mut doubt) = tried.best()?;
        for _ in 0..if settled { 0 } else { AGAIN } {
            // What was believed so far may have bent the frequency. Measured by
            // the best call found, it is searched once more.
            let symbols = burst.measure(&layout.whole(words));
            let mut tried = Tried::new(layout, &symbols.y, symbols.noise);
            tried.all_of(&lists);
            tried.all_of(&words.map(|w| vec![w]));
            hold_one(layout, map, &symbols, &odds, &mut tried);
            (words, doubt) = tried.best()?;
        }
        return Some(finish(
            layout,
            burst,
            words,
            doubt,
            settled.then_some(round),
        ));
    }
    None
}

/// The search for a call that would not settle. One right word pins
/// its share of the turns, and the others then follow at levels where all
/// together do not. So each word near what a block is believed to be is held
/// as certain in its turn, and the others are read again with it. Words that
/// are not woven together do not help each other so, and one is held in each
/// weave at once.
fn hold_one<const B: usize, const N: usize, const ALL: usize>(
    layout: &Layout<B, N, ALL>,
    map: &mut Map,
    symbols: &Symbols<ALL>,
    odds: &[[f32; 32]; B],
    tried: &mut Tried<B, N, ALL>,
) {
    let mut learnt = [[0f32; 2]; N];
    let mut unused = head(ALL - N);
    let by = layout.by;
    for held in 0..by {
        let near: Vec<Vec<u32>> = (held..B)
            .step_by(by)
            .map(|b| nearest(&odds[b], HELD))
            .collect();
        for nth in 0..HELD {
            let mut told = [[0f32; 2]; N];
            for (weave, near) in near.iter().enumerate() {
                for i in 0..32 {
                    let one = near[nth] >> (31 - i) & 1 == 1;
                    told[layout.place(weave * by + held, i / 2)][i % 2] =
                        if one { -CERTAIN } else { CERTAIN };
                }
            }
            walk(symbols, &told, &mut learnt, &mut unused);
            tried.all_of(&std::array::from_fn(|b| {
                if b % by == held {
                    vec![near[b / by][nth]]
                } else {
                    nearest(&check(layout, map, b, &learnt, &mut told), BESIDE)
                }
            }));
        }
    }
}

fn finish<const B: usize, const N: usize, const ALL: usize>(
    layout: &Layout<B, N, ALL>,
    burst: &mut impl Measure<ALL>,
    words: [u32; B],
    doubt: f32,
    rounds: Option<u32>,
) -> Decoded<B, ALL> {
    let known = ALL - N;
    let sent = layout.whole(words);
    let symbols = burst.measure(&sent);
    let off: f32 = (known..ALL)
        .map(|k| (symbols.y[k] - sent[k]).norm_sqr())
        .sum();
    let nearest = |y: Complex<f32>| (y.arg() / std::f32::consts::FRAC_PI_2).round() as i32 as u8;
    let mut before = nearest(symbols.y[known - 1]);
    let mut repaired = 0;
    for (k, t) in layout.turns(words).iter().enumerate() {
        let now = nearest(symbols.y[known + k]);
        let plain = bits_of(now.wrapping_sub(before) & 3);
        let read = bits_of(*t);
        repaired += (plain[0] != read[0]) as u32 + (plain[1] != read[1]) as u32;
        before = now;
    }
    Decoded {
        blocks: words.map(info),
        rounds,
        repaired,
        spread: off / N as f32 / symbols.noise.max(LEAST),
        doubt,
        symbols,
        sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{given, known, Known, CALL_A};
    use crate::ALL;
    use monas_dsp::testkit::Rng;

    #[test]
    fn a_call_comes_through_its_turns() {
        let words = CALL_A.info().map(crate::code::encode);
        let t = RING.turns(words);
        // The first block's first two bits ride on the last symbol.
        assert_eq!(
            bits_of(t[CALL - 1]),
            [words[0] >> 31 == 1, words[0] >> 30 & 1 == 1]
        );
        assert_eq!(RING.path(words)[0], (2 + t[0]) & 3);
    }

    /// Noise the usual receiver loses nine calls in ten to.
    #[test]
    fn with_the_burst_known_nearly_every_call_is_read_at_4_db() {
        let (mut rng, mut map) = (Rng::new(3), Map::default());
        let noise = 10f64.powf(-0.4);
        let read = (0..60)
            .filter(|_| {
                let y = given(&CALL_A, &rng.noise(ALL, noise));
                known(&mut map, y, noise as f32, &CALL_A) == Known::Right
            })
            .count();
        assert!(read >= 54, "{read} of 60");
    }

    #[test]
    fn a_call_with_next_to_no_noise_is_read_at_once() {
        let y = given(&CALL_A, &[Complex::default(); ALL]);
        for noise in [1e-1, 1e-2, 1e-4, 0.0] {
            assert_eq!(known(&mut Map::default(), y, noise, &CALL_A), Known::Right);
        }
    }

    /// The first 48 symbols of real calls, as another receiver took them off
    /// the air at Doha in 2020 (Oligeri, Sciancalepore, Di Pietro; CC BY 4.0),
    /// with what that receiver read. Not in the repository: one line a call,
    /// satellite, beam, latitude, longitude, height, confidence, then 60 pairs.
    #[test]
    #[ignore = "needs a recording: MONAS_IRIDIUM_CALLS"]
    fn real_calls_are_read_as_their_publishers_read_them() {
        let path = std::env::var("MONAS_IRIDIUM_CALLS").expect("a path");
        let extra: Option<f64> = std::env::var("MONAS_IRIDIUM_DB")
            .ok()
            .and_then(|v| v.parse().ok());
        let (mut rng, mut map) = (Rng::new(1), Map::default());
        let (mut n, mut read, mut wrong, mut usual) = (0, 0, 0, 0);
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let v: Vec<f64> = line.split(' ').map(|v| v.parse().unwrap()).collect();
            let mut s: [Complex<f32>; 12 + CALL] =
                std::array::from_fn(|k| Complex::new(v[6 + 2 * k] as f32, v[7 + 2 * k] as f32));
            let power = s.iter().map(|s| s.norm_sqr()).sum::<f32>() / s.len() as f32;
            if let Some(db) = extra {
                let noise = rng.noise(s.len(), power as f64 * 10f64.powf(-db / 10.0));
                s.iter_mut().zip(noise).for_each(|(s, z)| *s += z);
            }
            let same = |blocks: Option<[u32; 3]>| {
                let c = blocks.and_then(crate::RingCall::from_info)?;
                Some(
                    c.satellite as f64 == v[0]
                        && (v[1] == 0.0 || c.beam as f64 == v[1])
                        && (c.latitude_geocentric() - v[2]).abs() < 0.02
                        && (c.longitude() - v[3]).abs() < 0.02,
                )
            };
            n += 1;
            match same(crate::testing::recorded(&mut map, &s)) {
                Some(true) => read += 1,
                Some(false) => wrong += 1,
                None => {}
            }
            usual += (same(crate::testing::usual_recorded(&s)) == Some(true)) as u32;
        }
        println!("{n} calls: {read} read right, {wrong} wrong; the usual way {usual}");
        assert!(extra.is_some() || (read as f64 >= 0.995 * n as f64 && wrong == 0));
    }
}
