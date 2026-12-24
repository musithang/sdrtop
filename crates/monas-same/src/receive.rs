// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A channel's sound to the alerts in it.
//!
//! **The tones.** A bit is 1.92 ms of 2083.3 Hz (one) or 1562.5 Hz (zero),
//! exactly four or three cycles, so over one bit the two are blind to each
//! other. Each sample ends a window one bit long, and how much more of the
//! one tone is in it than of the other is the sample's *lean*: above zero a
//! one, below it a zero, and near it a bit the noise has a say in. The lean
//! keeps the tones' strength, so a bit that nearly drowned counts for little
//! when copies are added; everything it is compared by is relative, so the
//! sound's own level does not matter.
//!
//! **The start.** Every burst opens with the same sixteen bytes and `ZCZC`
//! or `NNNN`. The leans of the last [`SYNC_BITS`] bits are held against that
//! pattern at every sample, which finds a burst well under the noise its text
//! can be read in, and sets its timing to the sample. The four letters are
//! held to a score of their own ([`IDENT_MIN`]): the network sends the
//! preamble alone for up to a minute to line its transmitters up, and that
//! is not an alert.
//!
//! **The clock.** A long header is over two thousand bits with nothing to
//! keep time by, and the instruction lets a bit be a microsecond off, a
//! whole bit by its end. A burst is kept until it is over and read at the
//! rate that makes its leans strongest.
//!
//! **Three copies.** Two that read the same are the message, as the
//! instruction has it (NWSI 10-1712 B.3), and it is given at once, before
//! the third. Failing that, the copies' leans are added bit by bit, a
//! surer bit counting for more, and the sum is read; it is taken only when
//! the chance of a wrong bit in it is small ([`DOUBT_MAX`]). A single copy is given
//! as one copy. Whatever cannot be read is [`Heard::Unread`]: something was
//! sent, and what it said is not known.

use std::f64::consts::TAU;

use crate::header::{self, Header, MOST_PLACES};

/// A bit, seconds.
const BIT_S: f64 = 1.92e-3;
const ONE_HZ: f64 = 6250.0 / 3.0;
const ZERO_HZ: f64 = 1562.5;
/// The least rate a receiver takes: the tones and room over them.
pub const MIN_RATE_HZ: f64 = 6_000.0;

const PREAMBLE: u8 = 0xAB;
/// The preamble's bytes, all told and those the start is looked for with:
/// the first few may be lost to whatever was on before.
const PREAMBLE_BYTES: usize = 16;
const SOUGHT_BYTES: usize = 12;
/// The bits a start is looked for with, and the last of them, its letters'.
const SYNC_BITS: usize = SOUGHT_BYTES * 8 + IDENT_BITS;
const IDENT_BITS: usize = 32;
/// How alike the pattern the leans must be, of 1: nearly seven standard
/// deviations out for noise.
const SYNC_MIN: f32 = 0.6;
/// The same of the four letters alone.
const IDENT_MIN: f32 = 0.45;
/// The bits a start waits for a better one.
const SETTLE_BITS: usize = 24;

/// The longest text after `ZCZC`: every place taken.
const LONGEST_BYTES: usize = 4 + 4 + MOST_PLACES * 7 + 5 + 1 + 7 + 1 + 9;
/// The bits over which a burst's tones are looked for to see it over.
const OVER_BITS: usize = 64;
/// A burst is over when its tones' share of the sound has come this far of
/// the way down from the preamble's to noise's.
const OVER_SHARE: f64 = 0.75;
/// How far off its rate a sender's bit may be, and the steps it is tried in,
/// parts per million: a microsecond, and a sound card's own error over it.
const CLOCK_PPM: i32 = 700;
const CLOCK_STEP_PPM: i32 = 50;

/// The most a header the copies' sum gives may be in doubt: the chance that
/// some bit of it is wrong, by each bit's lean against the spread of them
/// all. Measured, the chance is what it says: of 21 headers between 2 and
/// 40 % in doubt one was wrong where two were expected, and of 705 under
/// 2 % none.
const DOUBT_MAX: f64 = 0.01;
/// The copies one message is sent in.
const COPIES: usize = 3;
/// The wait for another copy after one: its own length again, for one that
/// was missed, and this.
const WAIT_S: f64 = 2.8;
/// Ends of message this near are the same one's.
const SAME_END_S: f64 = 4.0;

/// What the three copies were.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copies {
    /// How many were heard when the message was given.
    pub heard: u8,
    /// How many of those read, each on its own, as the message does. Two or
    /// more is what the instruction asks; none is a message only their sum
    /// could give.
    pub agreed: u8,
}

/// A header received.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub header: Header,
    /// The header as sent, from `ZCZC` to its last dash.
    pub text: String,
    pub copies: Copies,
    /// How far the bits stand out from their own spread, dB.
    pub decision_db: f64,
    /// How slow the sender's bits run by this receiver's clock.
    pub clock_ppm: i32,
    /// Where in the stream its first copy begins and its last ends, samples.
    pub from: u64,
    pub to: u64,
}

/// What was heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Message(Message),
    /// A header began and could not be read, in as many copies.
    Unread {
        copies: u8,
        from: u64,
        to: u64,
    },
    /// The end of a message, at this sample.
    End {
        at: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ident {
    Header,
    End,
}

/// A burst under way.
struct Burst {
    /// The sample its letters end at.
    at: u64,
    /// The tones' share of the sound over its preamble.
    share: f64,
}

/// One copy, read.
struct Copy {
    /// The leans of the text's bits after `ZCZC`.
    leans: Vec<f32>,
    /// It on its own, if it reads.
    read: Option<(Header, String)>,
    decision_db: f64,
    clock_ppm: i32,
    from: u64,
    to: u64,
}

/// A start seen, not yet known to be the best of the samples about it.
#[derive(Clone, Copy)]
struct Start {
    at: u64,
    score: f32,
    ident: Ident,
}

/// Listens to one channel's sound for alerts. Fed in blocks of any size it
/// hears what it would fed whole.
pub struct Receiver {
    rate_hz: f64,
    per_bit: f64,
    /// The two tones' windows, cosine and sine.
    taps: Vec<[f32; 4]>,
    /// The last of the sound, a window's worth.
    sound: Vec<f32>,
    /// Each sample's lean and its tones' share, from sample `base` on.
    leans: Vec<f32>,
    shares: Vec<f32>,
    base: u64,
    now: u64,
    pattern: [[f32; SYNC_BITS]; 2],
    start: Option<Start>,
    burst: Option<Burst>,
    copies: Vec<Copy>,
    /// The group's message was given already.
    given: bool,
    ended: Option<u64>,
}

/// How alike the leans are the pattern, 1 for the same and 0 for nothing in
/// common, whatever their size.
fn alike(pattern: &[f32], leans: &[f32]) -> f32 {
    let dot: f32 = pattern.iter().zip(leans).map(|(p, v)| p * v).sum();
    let power: f32 = leans.iter().map(|v| v * v).sum();
    if power > 0.0 {
        dot / (power * leans.len() as f32).sqrt()
    } else {
        0.0
    }
}

/// A byte's bits, first sent first, as leans.
fn leans_of(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes
        .iter()
        .flat_map(|b| (0..8).map(move |i| if b >> i & 1 == 1 { 1.0 } else { -1.0 }))
}

/// The bytes the leans' signs spell. The eighth bit is a filler either way
/// up (47 CFR 11.31 (a)), and is dropped.
fn bytes_of(leans: &[f32]) -> Vec<u8> {
    leans
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| (0..7).fold(0, |b, i| b | u8::from(c[i] > 0.0) << i))
        .collect()
}

/// The header the leans after `ZCZC` spell, and its text.
fn header_of(leans: &[f32]) -> Option<(Header, String)> {
    let mut text = b"ZCZC".to_vec();
    text.extend(bytes_of(leans));
    let (header, n) = header::read(&text)?;
    let text = text[..n].iter().map(|&c| char::from(c)).collect();
    Some((header, text))
}

impl Receiver {
    /// For sound at `rate_hz`; None under [`MIN_RATE_HZ`], where the upper
    /// tone does not fit.
    pub fn new(rate_hz: f64) -> Option<Self> {
        if !(rate_hz.is_finite() && rate_hz >= MIN_RATE_HZ) {
            return None;
        }
        let per_bit = rate_hz * BIT_S;
        let n = per_bit.ceil() as usize;
        let taps = (0..n)
            .map(|i| {
                // The oldest sample counts for the part of it in the bit.
                let w = if i == 0 {
                    per_bit - (n - 1) as f64
                } else {
                    1.0
                };
                let (a, b) = (
                    TAU * ONE_HZ * i as f64 / rate_hz,
                    TAU * ZERO_HZ * i as f64 / rate_hz,
                );
                [a.cos(), a.sin(), b.cos(), b.sin()].map(|v| (w * v) as f32)
            })
            .collect();
        let pattern = [b"ZCZC", b"NNNN"].map(|ident| {
            let mut p = [0.0; SYNC_BITS];
            let sent = leans_of(&[PREAMBLE; SOUGHT_BYTES])
                .chain(leans_of(ident))
                .collect::<Vec<_>>();
            p.copy_from_slice(&sent);
            p
        });
        Some(Self {
            rate_hz,
            per_bit,
            taps,
            sound: Vec::new(),
            leans: Vec::new(),
            shares: Vec::new(),
            base: 0,
            now: 0,
            pattern,
            start: None,
            burst: None,
            copies: Vec::new(),
            given: false,
            ended: None,
        })
    }

    /// Forget all but the count of samples: the stream broke, by `lost`
    /// samples. A message whose copies were cut short is given up on.
    pub fn broken(&mut self, lost: u64) {
        self.now += lost;
        self.base = self.now;
        self.sound.clear();
        self.leans.clear();
        self.shares.clear();
        self.start = None;
        self.burst = None;
        self.copies.clear();
        self.given = false;
    }

    /// The next of the sound; what it completed goes to `out`.
    pub fn push(&mut self, sound: &[f32], out: &mut Vec<Heard>) {
        let n = self.taps.len();
        for &x in sound {
            // A bad sample is no sound, not a poisoned window.
            self.sound.push(if x.is_finite() { x } else { 0.0 });
            self.now += 1;
            let (lean, share) = match self.sound.len().checked_sub(n) {
                Some(from) => self.tones(&self.sound[from..]),
                None => (0.0, 0.0),
            };
            self.leans.push(lean);
            self.shares.push(share);
            self.step(out);
            if self.sound.len() >= 4096 {
                self.sound.drain(..4096 - n);
            }
        }
        // What no burst can need any more.
        let keep = self
            .burst
            .as_ref()
            .map_or(self.now, |b| b.at.min(self.now))
            .saturating_sub(self.samples(SYNC_BITS + PREAMBLE_BYTES * 8) as u64);
        let old = keep.saturating_sub(self.base) as usize;
        if old >= 8192 {
            self.leans.drain(..old);
            self.shares.drain(..old);
            self.base = keep;
        }
    }

    fn samples(&self, bits: usize) -> usize {
        (bits as f64 * self.per_bit) as usize
    }

    /// The lean of a window (a clean tone's is its amplitude), and its tones' share of its power: one for the
    /// tones alone, about four samples' worth in the window for noise.
    fn tones(&self, window: &[f32]) -> (f32, f32) {
        let mut s = [0.0f32; 4];
        let mut power = 0.0f32;
        for (x, t) in window.iter().zip(&self.taps) {
            for (s, t) in s.iter_mut().zip(t) {
                *s += x * t;
            }
            power += x * x;
        }
        let (one, zero) = (s[0] * s[0] + s[1] * s[1], s[2] * s[2] + s[3] * s[3]);
        // Digital silence has no tones to speak of.
        if power < 1e-12 {
            return (0.0, 0.0);
        }
        let share = 2.0 * (one + zero) / (self.per_bit as f32 * power);
        let lean = 2.0 * (one.sqrt() - zero.sqrt()) / self.per_bit as f32;
        (lean, share)
    }

    /// The lean at a moment between samples, counted as samples are.
    fn lean_at(&self, at: f64) -> f32 {
        let at = at - 1.0 - self.base as f64;
        if at < 0.0 {
            return 0.0;
        }
        let (i, f) = (at as usize, at.fract() as f32);
        let a = self.leans.get(i).copied().unwrap_or(0.0);
        let b = self.leans.get(i + 1).copied().unwrap_or(a);
        a + (b - a) * f
    }

    /// How alike a start the last bits are, and whose. The four letters
    /// first: they alone turn away nearly every sample.
    fn score(&self) -> Option<(f32, Ident)> {
        let first = self.now as f64 - (SYNC_BITS - 1) as f64 * self.per_bit;
        if first < self.base as f64 + 1.0 {
            return None;
        }
        let text = SYNC_BITS - IDENT_BITS;
        let mut v = [0.0f32; SYNC_BITS];
        let fill = |v: &mut [f32], from: usize| {
            for (k, v) in v.iter_mut().enumerate() {
                *v = self.lean_at(first + (from + k) as f64 * self.per_bit);
            }
        };
        fill(&mut v[text..], text);
        let (letters, ident, p) = [Ident::Header, Ident::End]
            .into_iter()
            .zip(&self.pattern)
            .map(|(ident, p)| (alike(&p[text..], &v[text..]), ident, p))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        if letters < IDENT_MIN {
            return None;
        }
        fill(&mut v[..text], 0);
        let all = alike(p, &v);
        (all >= SYNC_MIN).then_some((all, ident))
    }

    /// The tones' mean share over the bits up to `to`.
    fn share(&self, bits: usize, to: u64) -> f64 {
        let to = (to - self.base) as usize;
        let from = to.saturating_sub(self.samples(bits));
        let s = &self.shares[from..to];
        s.iter().map(|&v| f64::from(v)).sum::<f64>() / s.len().max(1) as f64
    }

    /// One sample on.
    fn step(&mut self, out: &mut Vec<Heard>) {
        if let Some((score, ident)) = self.score() {
            if self.start.is_none_or(|s| score > s.score) {
                self.start = Some(Start {
                    at: self.now,
                    score,
                    ident,
                });
            }
        }
        // The best of those about it: with its last two letters still to
        // come a start is already half alike, the pattern being what it is.
        let settled = self.samples(SETTLE_BITS) as u64;
        if let Some(s) = self.start.take_if(|s| self.now - s.at >= settled) {
            self.close(s.at.saturating_sub(self.samples(SYNC_BITS) as u64), out);
            match s.ident {
                Ident::Header => {
                    if self.copies.len() >= COPIES {
                        self.settle(out);
                    }
                    self.burst = Some(Burst {
                        at: s.at,
                        share: self.share(SYNC_BITS, s.at),
                    });
                }
                Ident::End => {
                    self.settle(out);
                    let again = self
                        .ended
                        .is_some_and(|e| ((s.at - e) as f64) < SAME_END_S * self.rate_hz);
                    if !again {
                        out.push(Heard::End { at: s.at });
                    }
                    self.ended = Some(s.at);
                }
            }
        }
        if let Some(b) = &self.burst {
            let since = (self.now - b.at) as usize;
            let noise = 4.0 / self.per_bit;
            let least = noise + (b.share - noise) * (1.0 - OVER_SHARE);
            // Now and then is enough, and a sum over the window each time.
            let over = since >= self.samples(OVER_BITS)
                && since.is_multiple_of(self.per_bit as usize)
                && self.share(OVER_BITS, self.now) < least;
            if over || since >= self.samples(LONGEST_BYTES * 8 + 8) {
                self.close(self.now, out);
            }
        } else if let Some(last) = self.copies.last() {
            let wait = (last.to - last.from) + (WAIT_S * self.rate_hz) as u64;
            if self.start.is_none() && self.now.saturating_sub(last.to) > wait {
                self.settle(out);
            }
        }
    }

    /// The burst under way is over by `to`: read it, and give the message if
    /// it is the second to say it.
    fn close(&mut self, to: u64, out: &mut Vec<Heard>) {
        let Some(b) = self.burst.take() else {
            return;
        };
        let copy = self.read(&b, to.max(b.at));
        let same = |c: &&Copy| c.read.is_some() && c.read == copy.read;
        let agreed = self.copies.iter().filter(same).count() + 1;
        self.copies.push(copy);
        if agreed >= 2 && !self.given {
            let (header, text) = self
                .copies
                .last()
                .and_then(|c| c.read.clone())
                .expect("read");
            self.give(header, text, agreed as u8, out);
        }
    }

    /// The burst's bits at the rate and moment that make them strongest.
    fn read(&self, b: &Burst, to: u64) -> Copy {
        let bits = ((to - b.at) as f64 / self.per_bit) as usize;
        let strength = |ppm: i32, off: f64| -> f32 {
            let p = self.per_bit * (1.0 + f64::from(ppm) * 1e-6);
            (0..bits)
                .map(|k| self.lean_at(b.at as f64 + off + (k + 1) as f64 * p).abs())
                .sum()
        };
        let mut best = (f32::NEG_INFINITY, 0, 0.0);
        for ppm in (-CLOCK_PPM..=CLOCK_PPM).step_by(CLOCK_STEP_PPM as usize) {
            for off in [-0.08, 0.0, 0.08].map(|o| o * self.per_bit) {
                let s = strength(ppm, off);
                if s > best.0 {
                    best = (s, ppm, off);
                }
            }
        }
        let (_, ppm, off) = best;
        let p = self.per_bit * (1.0 + f64::from(ppm) * 1e-6);
        let leans: Vec<f32> = (0..bits)
            .map(|k| self.lean_at(b.at as f64 + off + (k + 1) as f64 * p))
            .collect();
        let read = header_of(&leans);
        // The bits after the text's last are the sound that followed it.
        let sent = read.as_ref().map_or(bits, |(_, t)| (t.len() - 4) * 8);
        let size: Vec<f64> = leans[..sent].iter().map(|v| f64::from(v.abs())).collect();
        let mean = size.iter().sum::<f64>() / size.len().max(1) as f64;
        let var = size.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / size.len().max(1) as f64;
        Copy {
            read,
            decision_db: 20.0 * (mean / var.sqrt().max(1e-3)).max(1e-3).log10(),
            clock_ppm: ppm,
            from: b
                .at
                .saturating_sub(self.samples((PREAMBLE_BYTES + 4) * 8) as u64),
            to: b.at + (sent as f64 * p) as u64,
            leans,
        }
    }

    /// No more copies come: give what they say together, unless it was
    /// given already.
    fn settle(&mut self, out: &mut Vec<Heard>) {
        if !self.copies.is_empty() && !self.given {
            match self.sum() {
                Some((header, text)) => {
                    let same = |c: &&Copy| c.read.as_ref().is_some_and(|(_, t)| *t == text);
                    let agreed = self.copies.iter().filter(same).count() as u8;
                    self.give(header, text, agreed, out);
                }
                None => out.push(Heard::Unread {
                    copies: self.copies.len() as u8,
                    from: self.copies[0].from,
                    to: self.copies.last().map_or(0, |c| c.to),
                }),
            }
        }
        self.copies.clear();
        self.given = false;
    }

    /// The copies' leans added and read, unless in doubt.
    fn sum(&self) -> Option<(Header, String)> {
        let longest = self.copies.iter().map(|c| c.leans.len()).max()?;
        // Each copy at one size, and no click in one louder than the rest.
        let copies: Vec<Vec<f32>> = self
            .copies
            .iter()
            .map(|c| {
                let mean =
                    c.leans.iter().map(|v| v.abs()).sum::<f32>() / c.leans.len().max(1) as f32;
                let size = mean.max(f32::MIN_POSITIVE);
                c.leans
                    .iter()
                    .map(|v| (v / size).clamp(-2.0, 2.0))
                    .collect()
            })
            .collect();
        let sum: Vec<f32> = (0..longest)
            .map(|k| copies.iter().filter_map(|c| c.get(k)).sum())
            .collect();
        let read = header_of(&sum)?;
        let sent = &sum[..(read.1.len() - 4) * 8];
        let size = |v: &f32| f64::from(v.abs());
        let mean = sent.iter().map(size).sum::<f64>() / sent.len() as f64;
        let var = sent.iter().map(|v| (size(v) - mean).powi(2)).sum::<f64>() / sent.len() as f64;
        let doubt: f64 = sent
            .iter()
            .map(|v| 1.0 / (1.0 + (2.0 * mean * size(v) / var.max(1e-9)).exp()))
            .sum();
        (doubt <= DOUBT_MAX).then_some(read)
    }

    fn give(&mut self, header: Header, text: String, agreed: u8, out: &mut Vec<Heard>) {
        let best = self
            .copies
            .iter()
            .max_by(|a, b| a.decision_db.total_cmp(&b.decision_db))
            .expect("a message has a copy");
        out.push(Heard::Message(Message {
            header,
            text,
            copies: Copies {
                heard: self.copies.len() as u8,
                agreed,
            },
            decision_db: best.decision_db,
            clock_ppm: best.clock_ppm,
            from: self.copies[0].from,
            to: self.copies.last().map_or(0, |c| c.to),
        }));
        self.given = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{alert, burst, quiet, thrice};
    use monas_dsp::testkit::{ragged, Rng};

    const RATE: f64 = 8_000.0;
    const WEEKLY: &str = "ZCZC-WXR-RWT-017057-017095-017123-017125-017113-017143-017175-017179-017203+0100-3571730-KILX/NWS-";

    fn hear(sound: &[f32], rate: f64) -> Vec<Heard> {
        let mut out = Vec::new();
        Receiver::new(rate).unwrap().push(sound, &mut out);
        out
    }

    fn message(h: &Heard) -> &Message {
        match h {
            Heard::Message(m) => m,
            other => panic!("not a message: {other:?}"),
        }
    }

    #[test]
    fn an_alert_is_one_message_and_one_end() {
        for rate in [8_000.0, 11_025.0, 48_000.0] {
            let out = hear(&alert(WEEKLY, 5.0, rate), rate);
            assert_eq!(out.len(), 2, "{rate}: {out:?}");
            let m = message(&out[0]);
            assert_eq!(m.text, WEEKLY);
            assert_eq!(m.header.places.len(), 9);
            assert_eq!((m.copies.heard, m.copies.agreed), (2, 2), "at once");
            assert!(m.clock_ppm.abs() <= 50 && m.decision_db > 15.0, "{m:?}");
            let Heard::End { at } = out[1] else {
                panic!("{out:?}")
            };
            // The first of the three ends, after the header, the alarm and
            // the voice.
            let sent = 3.0 * (1.0 + 0.00192 * 8.0 * (16 + WEEKLY.len()) as f64);
            let end = sent + 2.0 + 9.0 + 5.0 + 1.0 + 0.00192 * 160.0;
            assert!((at as f64 / rate - end).abs() < 0.01, "{at} at {rate}");
        }
    }

    #[test]
    fn a_message_says_where_in_the_stream_it_was() {
        let m = hear(&thrice(WEEKLY, RATE, 3.0), RATE);
        let m = message(&m[0]);
        let long = 0.00192 * 8.0 * (16 + WEEKLY.len()) as f64;
        assert!((m.from as f64 / RATE - 1.0).abs() < 0.005, "{m:?}");
        assert!((m.to as f64 / RATE - (2.0 + 2.0 * long)).abs() < 0.005);
    }

    #[test]
    fn blocks_of_any_size_hear_the_same() {
        let sound = alert(WEEKLY, 2.0, RATE);
        let mut r = Receiver::new(RATE).unwrap();
        let (mut out, mut at) = (Vec::new(), 0);
        for n in ragged(sound.len(), 7) {
            r.push(&sound[at..at + n], &mut out);
            at += n;
        }
        assert_eq!(out, hear(&sound, RATE));
    }

    /// The longest header there is, its sender's clock at each end of what
    /// the instruction allows.
    #[test]
    fn the_longest_header_is_read_from_a_clock_a_microsecond_off() {
        let text = format!(
            "ZCZC-WXR-SVA{}+0600-0011200-KILX/NWS-",
            "-017143".repeat(31)
        );
        for ppm in [-520.0, 0.0, 520.0] {
            let mut sound = Vec::new();
            for _ in 0..2 {
                sound.extend(quiet(1.0, RATE));
                sound.extend(burst(&text, RATE, ppm));
            }
            sound.extend(quiet(8.0, RATE));
            let out = hear(&sound, RATE);
            let m = message(&out[0]);
            assert_eq!(m.text, text);
            assert!((f64::from(m.clock_ppm) - ppm).abs() <= 60.0, "{m:?}");
        }
    }

    /// Whatever the audio did to the tones' balance.
    #[test]
    fn a_tilt_between_the_tones_is_read_through() {
        let mut last = 0.0;
        let tilted: Vec<f32> = thrice(WEEKLY, RATE, 3.0)
            .into_iter()
            .map(|x| {
                let y = 0.02 * (x - 0.6 * last);
                last = x;
                y
            })
            .collect();
        assert_eq!(message(&hear(&tilted, RATE)[0]).text, WEEKLY);
    }

    /// `bytes` of each copy lost to a click, never the same in two.
    fn clicked(bytes: usize) -> Vec<f32> {
        let mut rng = Rng::new(3);
        let per = 8.0 * 0.00192 * RATE;
        let mut out = Vec::new();
        for copy in 0..3 {
            let mut b = burst(WEEKLY, RATE, 0.0);
            let from = ((16 + 10 + copy * 20) as f64 * per) as usize;
            let n = (bytes as f64 * per) as usize;
            for (x, z) in b[from..from + n].iter_mut().zip(rng.noise(n, 2.0)) {
                *x = z.re;
            }
            out.extend(quiet(1.0, RATE));
            out.extend(b);
        }
        out.extend(quiet(6.0, RATE));
        out
    }

    #[test]
    fn three_spoiled_copies_are_read_together() {
        let out = hear(&clicked(4), RATE);
        let m = message(&out[0]);
        assert_eq!(m.text, WEEKLY);
        assert_eq!((m.copies.heard, m.copies.agreed), (3, 0));
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn one_copy_is_given_as_one() {
        let mut sound = quiet(1.0, RATE);
        sound.extend(burst(WEEKLY, RATE, 0.0));
        sound.extend(quiet(6.0, RATE));
        let out = hear(&sound, RATE);
        assert_eq!(out.len(), 1);
        let m = message(&out[0]);
        assert_eq!((m.copies.heard, m.copies.agreed), (1, 1));
    }

    #[test]
    fn a_header_that_cannot_be_read_is_told_as_that() {
        let out = hear(&thrice("ZCZC-WXR-???", RATE, 6.0), RATE);
        assert!(
            matches!(out[..], [Heard::Unread { copies: 3, .. }]),
            "{out:?}"
        );
    }

    /// Two alerts one after the other are two, the second's header not
    /// taken for the first's third copy.
    #[test]
    fn two_alerts_are_two_messages() {
        let tornado = "ZCZC-WXR-TOR-017143+0030-3571731-KILX/NWS-";
        let mut sound = alert(WEEKLY, 1.0, RATE);
        sound.extend(alert(tornado, 1.0, RATE));
        let out = hear(&sound, RATE);
        let texts: Vec<&str> = out
            .iter()
            .map(|h| match h {
                Heard::Message(m) => m.text.as_str(),
                Heard::End { .. } => "end",
                Heard::Unread { .. } => "unread",
            })
            .collect();
        assert_eq!(texts, [WEEKLY, "end", tornado, "end"]);
    }

    /// The network lines its transmitters up on the preamble alone, up to a
    /// minute of it, and on steady tones.
    #[test]
    fn a_minute_of_preamble_or_of_a_tone_is_no_alert() {
        let ab: String = String::new();
        let mut sound = Vec::new();
        for _ in 0..240 {
            sound.extend(burst(&ab, RATE, 0.0));
        }
        for hz in [1050.0, 1562.5, 2083.3] {
            sound.extend((0..80_000).map(|n| (TAU * hz * f64::from(n) / RATE).sin() as f32));
        }
        assert_eq!(hear(&sound, RATE), []);
    }

    #[test]
    fn a_break_in_the_stream_joins_nothing_across_it() {
        let sound = thrice(WEEKLY, RATE, 3.0);
        let mut r = Receiver::new(RATE).unwrap();
        let mut out = Vec::new();
        // Into the second copy, and the third whole after the gap.
        let cut = (1.0 + 1.75 + 1.0 + 0.9) * RATE;
        r.push(&sound[..cut as usize], &mut out);
        r.broken(1000);
        r.push(&sound[cut as usize + 1000..], &mut out);
        r.push(&quiet(6.0, RATE), &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        let m = message(&out[0]);
        assert_eq!((m.copies.heard, m.copies.agreed), (1, 1));
        let long = 0.00192 * 8.0 * (16 + WEEKLY.len()) as f64;
        assert!((m.from as f64 / RATE - (3.0 + 2.0 * long)).abs() < 0.005);
    }

    /// Not this crate's own making: two of the three bursts of NOAA's sample
    /// of the encoding (Same.wav on Wikimedia Commons, public domain), at
    /// 8 kHz. Its station's name is a letter short of the eight.
    #[test]
    fn noaas_own_sample_is_read() {
        let mut sound: Vec<f32> = include_bytes!("fixtures/noaa_sample.s16")
            .as_chunks()
            .0
            .iter()
            .map(|&b| f32::from(i16::from_le_bytes(b)) / 32_768.0)
            .collect();
        sound.extend(quiet(1.0, RATE));
        let out = hear(&sound, RATE);
        let m = message(&out[0]);
        assert_eq!(
            m.text,
            "ZCZC-EAS-RWT-012057-012081-012101-012103-012115+0030-2780415-WTSP/TV-"
        );
        assert_eq!((m.copies.heard, m.copies.agreed), (2, 2));
        assert_eq!(m.header.sender, "WTSP/TV");
    }

    #[test]
    fn bad_samples_and_rates_are_refused() {
        assert!(Receiver::new(4_000.0).is_none() && Receiver::new(f64::NAN).is_none());
        let mut sound = thrice(WEEKLY, RATE, 3.0);
        sound[300] = f32::NAN;
        sound[400] = f32::INFINITY;
        assert_eq!(message(&hear(&sound, RATE)[0]).text, WEEKLY);
    }
}
