// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A transmitter, for tests: RDS groups as bits, and the MPX baseband a
//! broadcaster would put them on. Here rather than in one test module so the
//! engine's tests can send a named station through the whole listening chain.

use std::f64::consts::TAU;

use crate::demod::{BITRATE, PILOT_HZ, SUBCARRIER_HZ};
use crate::{encode_block, BlockOffset, BLOCK_BITS};

/// The 104 bits of one version A group from its four information words.
pub fn group_bits(info: [u16; 4]) -> Vec<u8> {
    let offs = [
        BlockOffset::A,
        BlockOffset::B,
        BlockOffset::C,
        BlockOffset::D,
    ];
    let mut bits = Vec::new();
    for (w, off) in info.iter().zip(offs.iter()) {
        let block = encode_block(*w, *off);
        for i in (0..BLOCK_BITS).rev() {
            bits.push(((block >> i) & 1) as u8);
        }
    }
    bits
}

/// One pass of a station's name: the four 0A groups that carry it, with its
/// PI and programme type.
pub fn name_groups(pi: u16, pty: u8, name: &[u8; 8]) -> Vec<u8> {
    let mut bits = Vec::new();
    for segment in 0..4u16 {
        let b = (1 << 10) | ((pty as u16 & 0x1F) << 5) | segment;
        let at = 2 * segment as usize;
        let d = u16::from_be_bytes([name[at], name[at + 1]]);
        bits.extend(group_bits([pi, b, 0, d]));
    }
    bits
}

/// An MPX waveform carrying a pilot and an RDS bitstream, the way a broadcast
/// transmitter builds it: differential encoding, biphase symbols, on a
/// subcarrier locked to the pilot's third harmonic. In Hz of deviation.
pub fn mpx_with_rds(rate: f64, bits: &[u8], pilot_dev: f64, rds_dev: f64) -> Vec<f32> {
    let mut sym = false;
    let symbols: Vec<bool> = bits
        .iter()
        .map(|&b| {
            sym ^= b == 1;
            sym
        })
        .collect();
    let sps = rate / BITRATE;
    let n = (symbols.len() as f64 * sps) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / rate;
            let si = (i as f64 / sps) as usize;
            let first_half = (i as f64 / sps).fract() < 0.5;
            let high = symbols.get(si).copied().unwrap_or(false);
            let level = if high == first_half { 1.0 } else { -1.0 };
            let pilot = pilot_dev * (TAU * PILOT_HZ * t).sin();
            let rds = rds_dev * level * (TAU * SUBCARRIER_HZ * t).sin();
            (pilot + rds) as f32
        })
        .collect()
}
