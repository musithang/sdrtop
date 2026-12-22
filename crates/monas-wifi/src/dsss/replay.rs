// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A recording read for the tests run by hand: its frames' DATA, one after
//! another, as the receive chain finds and reads them.

use std::io::Read as _;
use std::time::{Duration, Instant};

use num_complex::Complex;

use super::payload::{self, Data, Fault};
use super::receive::{examine, needs, Read, SyncDetector, Verdict};

/// Each frame of the ci8 recording at `path`, 20 Msps on a channel centre,
/// whose DATA is read: given to `each` with the samples held, the stream
/// pair they start at, and what was read. Returns the SYNCs found and the
/// time reading DATA took.
pub fn frames(
    path: &str,
    mut each: impl FnMut(&[Complex<f32>], u64, &Read, Result<Data, Fault>),
) -> (usize, Duration) {
    // Read a block at a time and kept only as long as a frame can last: a
    // minute at 20 Msps is 2.4 GB.
    const BLOCK: usize = 131_072;
    let mut file = std::fs::File::open(path).unwrap();
    let mut bytes = vec![0u8; 2 * BLOCK];
    let (mut held, mut first) = (Vec::<Complex<f32>>::new(), 0u64);
    let mut detector = SyncDetector::new();
    let (mut syncs, mut waiting) = (Vec::new(), Vec::new());
    let (mut found, mut until, mut cost) = (0, 0, Duration::ZERO);
    while file.read_exact(&mut bytes).is_ok() {
        let mut block: Vec<Complex<f32>> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| Complex::new(p[0] as i8 as f32 / 128.0, p[1] as i8 as f32 / 128.0))
            .collect();
        // The radio's DC off, as the worker's feed takes it: turned by a
        // whole megahertz the chips' template is no longer blind to it, and
        // frames of this channel read as another's.
        let dc = block.iter().sum::<Complex<f32>>() / BLOCK as f32;
        block.iter_mut().for_each(|z| *z -= dc);
        let new = detector.push(first + held.len() as u64, &block);
        found += new.len();
        syncs.extend(new);
        held.extend(block);
        let end = first + held.len() as u64;
        syncs.retain(|f| {
            let Some((from, len)) = needs(f) else {
                return false;
            };
            if from + len as u64 > end {
                return true;
            }
            // A fade lets a frame's own chips be found again: a SYNC inside
            // a frame already read is that frame.
            if f.first < until {
                return false;
            }
            if let Some(Verdict::Frame(r)) = examine(&held, first, f) {
                if let (Ok(h), 0) = (r.header, r.shift_mhz) {
                    until = r.start + 20 * h.airtime_us(r.preamble) as u64;
                }
                waiting.extend(payload::needs(&r).map(|n| (n, r)));
            }
            false
        });
        waiting.retain(|((from, len), r)| {
            if from + *len as u64 > end {
                return true;
            }
            let start = Instant::now();
            let read = payload::read(&held, first, r);
            cost += start.elapsed();
            each(&held, first, r, read.expect("held until read"));
            false
        });
        // What a waiting frame still needs, and a header's length more.
        let keep = waiting
            .iter()
            .map(|((from, _), _)| *from)
            .min()
            .unwrap_or(end)
            .min(end.saturating_sub(8_000));
        held.drain(..keep.saturating_sub(first) as usize);
        first = first.max(keep);
    }
    (found, cost)
}
