// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Alerts made up for the tests, as sound: this crate's own and those of
//! the crates that run the receiver.

use std::f64::consts::TAU;

/// One burst: the preamble, then `text`, phase continuous at amplitude one,
/// its bits `ppm` slow of their rate.
pub fn burst(text: &str, rate_hz: f64, ppm: f64) -> Vec<f32> {
    let bits: Vec<bool> = [0xAB; 16]
        .into_iter()
        .chain(text.bytes())
        .flat_map(|b| (0..8).map(move |i| b >> i & 1 == 1))
        .collect();
    let per_bit = rate_hz * 1.92e-3 * (1.0 + ppm * 1e-6);
    let mut phase = 0.0f64;
    (0..(bits.len() as f64 * per_bit) as usize)
        .map(|n| {
            let one = bits[((n as f64 / per_bit) as usize).min(bits.len() - 1)];
            phase += TAU * if one { 6250.0 / 3.0 } else { 1562.5 } / rate_hz;
            phase.sin() as f32
        })
        .collect()
}

pub fn quiet(seconds: f64, rate_hz: f64) -> Vec<f32> {
    vec![0.0; (seconds * rate_hz) as usize]
}

/// `text` sent three times, a second apart, with a second before it and
/// `after_s` after.
pub fn thrice(text: &str, rate_hz: f64, after_s: f64) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..3 {
        out.extend(quiet(1.0, rate_hz));
        out.extend(burst(text, rate_hz, 0.0));
    }
    out.extend(quiet(after_s, rate_hz));
    out
}

/// A whole alert: the header, the 1050 Hz alarm, `voice_s` seconds in which
/// a voice would be, and the end of message.
pub fn alert(header: &str, voice_s: f64, rate_hz: f64) -> Vec<f32> {
    let mut out = thrice(header, rate_hz, 2.0);
    out.extend(
        (0..(9.0 * rate_hz) as usize).map(|n| (TAU * 1050.0 * n as f64 / rate_hz).sin() as f32),
    );
    out.extend(quiet(voice_s, rate_hz));
    out.extend(thrice("NNNN", rate_hz, 2.0));
    out
}
