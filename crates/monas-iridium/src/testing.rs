// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Made-up calls, and the two yardsticks the decoder is held against. Switched
//! on only from `[dev-dependencies]`, so no release build carries it.

use num_complex::Complex;

use crate::broadcast::{Broadcast, Says};
use crate::code::{encode, info, is_word, Map};
use crate::decode::{decode, quarter, Layout, Measure, Symbols, BROADCAST, RING};
use crate::sync::{level, rrc, tune, REACH};
use crate::{Message, RingCall, ALL, CALL, HEAD, RATE_HZ, SAMPLES_PER_SYMBOL as SPS, TONE, WORD};

/// A call with nobody's number in it: a satellite somewhere over the equator.
pub const CALL_A: RingCall = RingCall {
    satellite: 99,
    beam: 19,
    xyz: [1372, 1116, 271],
    interval: 48,
    slot: false,
    unknown: false,
    broadcast_sub_band: 7,
};

/// A broadcast that tells the time.
pub const BROADCAST_A: Broadcast = Broadcast {
    satellite: 99,
    beam: 19,
    slot: false,
    blocked: false,
    classes: 0xFFFF,
    sub_band: 28,
    channels: 2,
    says: Says::Time(643_975_381),
};

/// The tone, the word, what is said, and `more` symbols of `fill` as what follows
/// it, in quarter turns.
pub fn frame<M: Message>(says: &M, more: usize, fill: u8) -> Vec<u8> {
    let mut s = vec![0; TONE];
    s.extend(WORD);
    s.extend(says.path());
    for _ in 0..more {
        s.push((s[s.len() - 1] + fill) & 3);
    }
    s
}

/// How a burst sits in a stretch of samples.
#[derive(Clone, Copy)]
pub struct Sits {
    /// Where the first symbol is centred, in samples. Need not be whole.
    pub at: f64,
    pub offset_hz: f64,
    pub drift_hz_s: f64,
    /// Turns.
    pub phase: f64,
    /// The energy of a symbol; the noise power of a sample is on the same
    /// scale, so their ratio is Es/N0.
    pub energy: f64,
}

/// Add a burst of `symbols` to `x`.
pub fn add(x: &mut [Complex<f32>], symbols: &[u8], sits: Sits) {
    let end = sits.at + ((symbols.len() + REACH) * SPS) as f64;
    let from = (sits.at - (REACH * SPS) as f64).max(0.0) as usize;
    for (n, x) in x.iter_mut().enumerate().take(end as usize + 1).skip(from) {
        let t = (n as f64 - sits.at) / SPS as f64;
        let first = (t.ceil() as isize - REACH as isize).max(0) as usize;
        let mut v = Complex::<f64>::default();
        for (k, s) in symbols.iter().enumerate().skip(first).take(2 * REACH + 1) {
            let a = quarter(*s);
            v += Complex::new(a.re as f64, a.im as f64) * rrc(t - k as f64);
        }
        let sec = n as f64 / RATE_HZ;
        let turns = sits.phase + sits.offset_hz * sec + 0.5 * sits.drift_hz_s * sec * sec;
        let (s, c) = (std::f64::consts::TAU * turns).sin_cos();
        let v = v * Complex::new(c, s) * sits.energy.sqrt();
        *x += Complex::new(v.re as f32, v.im as f32);
    }
}

/// The 124 symbols of a call as a perfect receiver would have them, with
/// `noise` added.
pub fn given(call: &RingCall, noise: &[Complex<f32>]) -> [Complex<f32>; ALL] {
    let f = frame(call, 0, 0);
    std::array::from_fn(|k| quarter(f[k]) + noise[k])
}

/// Everything about the burst is known: nothing to measure.
struct Told<const ALL: usize>(Symbols<ALL>);
impl<const ALL: usize> Measure<ALL> for Told<ALL> {
    fn measure(&mut self, _: &[Complex<f32>; ALL]) -> Symbols<ALL> {
        self.0.clone()
    }
}

/// What reading 124 symbols came to when their true noise and phase are given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Right,
    /// A wrong call that fits the samples better than the right one: no
    /// decoder of any kind would have got this one.
    BeyondAnyone,
    Wrong,
}

/// Read `y` with everything about the burst given.
pub fn known(map: &mut Map, y: [Complex<f32>; ALL], noise: f32, call: &RingCall) -> Known {
    by_layout(&RING, map, y, noise, call.info())
}

/// The same for a broadcast that has `noise` added to each of its symbols, of
/// the power `level`. As many of them as `noise` must be are 143.
pub fn known_broadcast(
    map: &mut Map,
    noise: &[Complex<f32>],
    level: f32,
    sent: &Broadcast,
) -> Known {
    let f = frame(sent, 0, 0);
    let y = std::array::from_fn(|k| quarter(f[k]) + noise[k]);
    by_layout(&BROADCAST, map, y, level, sent.info())
}

fn by_layout<const B: usize, const N: usize, const ALL: usize>(
    layout: &Layout<B, N, ALL>,
    map: &mut Map,
    y: [Complex<f32>; ALL],
    noise: f32,
    sent: [u32; B],
) -> Known {
    let Some(d) = decode(layout, map, &mut Told(Symbols { y, noise })) else {
        return Known::Wrong;
    };
    if d.blocks == sent {
        return Known::Right;
    }
    let fits = |blocks: [u32; B]| -> f32 {
        layout
            .path(blocks.map(encode))
            .iter()
            .zip(&y[ALL - N..])
            .map(|(s, y)| (y * quarter(*s).conj()).re)
            .sum()
    };
    if fits(d.blocks) >= fits(sent) {
        Known::BeyondAnyone
    } else {
        Known::Wrong
    }
}

/// Symbols whose time is settled and whose phase, frequency and level are
/// not: what a recording of symbols, not of samples, leaves to measure. It
/// starts at the word.
struct Loose([Complex<f32>; ALL], f64);
impl Measure<ALL> for Loose {
    fn measure(&mut self, believed: &[Complex<f32>; ALL]) -> Symbols<ALL> {
        let mut known = *believed;
        known[..TONE].fill(Complex::default());
        // Twelve symbols say too little of the frequency to carry it over 48,
        // and the receiver that made the recording had taken it off.
        if known.iter().map(|k| k.norm_sqr()).sum::<f32>() > 30.0 {
            self.1 = tune(&self.0, &known, self.1);
        }
        let mut out = level(&self.0, &known, self.1);
        // The noise from every symbol that is all but certain.
        let sure = (TONE..ALL).filter(|k| known[*k].norm_sqr() > 0.9);
        let (n, off) = sure.fold((0, 0.0), |(n, sum), k| {
            (n + 1, sum + (out.y[k] - known[k]).norm_sqr())
        });
        out.noise = (off / (n - 2) as f32).max(0.02);
        // The tone, which the recording lacks, for the decoder's own sums.
        out.y[..TONE].fill(quarter(0));
        out
    }
}

/// Read a recorded word and call, whose tone was not kept.
pub fn recorded(map: &mut Map, s: &[Complex<f32>; 12 + CALL]) -> Option<[u32; 3]> {
    let y = std::array::from_fn(|k| {
        if k < TONE {
            Complex::default()
        } else {
            s[k - TONE]
        }
    });
    decode(&RING, map, &mut Loose(y, 0.0)).map(|d| d.blocks)
}

/// The usual receiver: each symbol decided as it comes, by a loop that follows
/// the phase, and up to two bits of a block repaired (three refused by the
/// parity). As gr-iridium with iridium-toolkit do it, given the burst's time,
/// frequency and first phase, which flatters it.
pub fn usual(y: &[Complex<f32>; ALL]) -> Option<[u32; 3]> {
    let mut phase = 0f32;
    let mut was = 0u8;
    let mut turns = [0u8; CALL];
    for (k, y) in y.iter().enumerate() {
        let v = y * Complex::from_polar(1.0, -phase);
        let s = (v.arg() / std::f32::consts::FRAC_PI_2).round() as i32 as u8 & 3;
        phase += 0.1 * (v * quarter(s).conj()).arg();
        if k >= HEAD {
            turns[k - HEAD] = s.wrapping_sub(was) & 3;
        }
        was = s;
    }
    let mut out = [0; 3];
    for (b, out) in out.iter_mut().enumerate() {
        let mut w = 0u32;
        for j in 0..16 {
            let [p, q] = crate::decode::bits_of(turns[RING.place(b, j)]);
            w = w << 2 | (p as u32) << 1 | q as u32;
        }
        *out = info(repair(w)?);
    }
    Some(out)
}

/// [`usual`] for a recorded word and call.
pub fn usual_recorded(s: &[Complex<f32>; 12 + CALL]) -> Option<[u32; 3]> {
    let gain: Complex<f32> = (0..12).map(|k| s[k] * quarter(WORD[k]).conj()).sum();
    let undo = gain.conj() / gain.norm_sqr().max(f32::MIN_POSITIVE);
    usual(&std::array::from_fn(|k| {
        if k < TONE {
            quarter(0)
        } else {
            s[k - TONE] * undo
        }
    }))
}

/// The word within two bits of `w`, if there is one.
pub fn repair(w: u32) -> Option<u32> {
    if is_word(w) {
        return Some(w);
    }
    for i in 0..32 {
        for j in i..32 {
            let v = w ^ (1 << i) ^ if i == j { 0 } else { 1 << j };
            if is_word(v) {
                return Some(v);
            }
        }
    }
    None
}
