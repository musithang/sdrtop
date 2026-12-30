// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! `replay <file>`: the calls in a recording of the ring channel, one a line.
//! The file is 250 000 samples a second of `cf32_le`, tuned to the channel.

use monas_iridium::{Receiver, Search, RATE_HZ};
use num_complex::Complex;

fn main() -> std::io::Result<()> {
    let path = std::env::args().nth(1).expect("replay <file>");
    let bytes = std::fs::read(path)?;
    let (words, _) = bytes.as_chunks::<4>();
    let (pairs, _) = words.as_chunks::<2>();
    let x: Vec<Complex<f32>> = pairs
        .iter()
        .map(|p| Complex::new(f32::from_le_bytes(p[0]), f32::from_le_bytes(p[1])))
        .collect();
    let mut receiver = Receiver::new(Search {
        centre_hz: 0.0,
        half_width_hz: 60_000.0,
    })
    .expect("the band fits");
    let mut print = |h: monas_iridium::Heard| {
        let (c, e) = (h.call, h.evidence);
        println!(
            "{:10.4} s  satellite {:3} beam {:2} {:9} {:7.2} {:8.2}  {:8.0} Hz  {:5.1} dB  {} repaired",
            e.word_at / RATE_HZ,
            c.satellite,
            c.beam,
            format!("{:?}", c.position()),
            c.latitude_geocentric(),
            c.longitude(),
            e.offset_hz,
            e.es_n0_db,
            e.repaired,
        );
    };
    receiver.push(0, &x, &mut print);
    receiver.finish(&mut print);
    println!("{:?}", receiver.stats());
    Ok(())
}
