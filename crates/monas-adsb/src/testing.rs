// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Clean Mode S bursts and published frames, for the tests of this crate and
//! of the crates that run it. Switched on only from `[dev-dependencies]`, so
//! no release build carries them.
//!
//! A burst is the ideal one: rectangular pulses, no noise, no carrier
//! offset. What a real receiver does to a burst is exercised in this
//! crate's own impairment tests; these exist so a worker or a screen can be
//! fed frames whose bytes are known.

use num_complex::Complex;

// The published frames below are Junzi Sun's worked examples in The 1090MHz
// Riddle: https://mode-s.org/1090mhz/content/ads-b/

/// Identification of KLM1023, ICAO 4840D6, type code 4.
pub const IDENTIFICATION: [u8; 14] = [
    0x8D, 0x48, 0x40, 0xD6, 0x20, 0x2C, 0xC3, 0x71, 0xC3, 0x2C, 0xE0, 0x57, 0x60, 0x98,
];

/// The even half of 40621D's airborne position, 38 000 ft, type code 11.
pub const POSITION_EVEN: [u8; 14] = [
    0x8D, 0x40, 0x62, 0x1D, 0x58, 0xC3, 0x82, 0xD6, 0x90, 0xC8, 0xAC, 0x28, 0x63, 0xA7,
];

/// The odd half of the same position. With the even half two seconds newer
/// the pair resolves to about 52.2572° N, 3.9194° E.
pub const POSITION_ODD: [u8; 14] = [
    0x8D, 0x40, 0x62, 0x1D, 0x58, 0xC3, 0x86, 0x43, 0x5C, 0xC4, 0x12, 0x69, 0x2A, 0xD6,
];

/// Subtype 1 velocity of 485020: ground track about 182.88°, -832 ft/min.
pub const VELOCITY_GROUND: [u8; 14] = [
    0x8D, 0x48, 0x50, 0x20, 0x99, 0x44, 0x09, 0x94, 0x08, 0x38, 0x17, 0x5B, 0x28, 0x4F,
];

/// Subtype 3 velocity of A05F21: true airspeed 375 kt, -2304 ft/min.
pub const VELOCITY_AIR: [u8; 14] = [
    0x8D, 0xA0, 0x5F, 0x21, 0x9B, 0x06, 0xB6, 0xAF, 0x18, 0x94, 0x00, 0xCB, 0xC3, 0x3F,
];

/// Whether the transmitter's pulse is on at `time_us` after the start of a
/// burst carrying `bytes`: the four preamble pulses, then one pulse a bit,
/// in the first half for a one and the second for a zero.
pub fn pulse_at(bytes: &[u8; 14], time_us: f64) -> bool {
    if time_us < 8.0 {
        return [0.0, 1.0, 3.5, 4.5]
            .iter()
            .any(|&start| (start..start + 0.5).contains(&time_us));
    }
    let data_us = time_us - 8.0;
    let bit = data_us.floor() as usize;
    if let Some(byte) = bytes.get(bit / 8) {
        let one = byte & (0x80 >> (bit % 8)) != 0;
        (data_us.fract() < 0.5) == one
    } else {
        false
    }
}

/// `pairs` IQ samples at `rate_hz` holding one burst of `bytes` that starts
/// `start_us` in, at `amplitude`. Each sample is the pulse's voltage averaged
/// over its sample period, as a receiver's filter would leave a clean pulse,
/// so a fractional start lands between samples the way a real one does.
pub fn iq_burst(
    bytes: &[u8; 14],
    rate_hz: f64,
    start_us: f64,
    amplitude: f32,
    pairs: usize,
) -> Vec<Complex<f32>> {
    const SUBSAMPLES: usize = 16;
    let period_us = 1e6 / rate_hz;
    (0..pairs)
        .map(|index| {
            let on = (0..SUBSAMPLES)
                .filter(|&sub| {
                    let fraction = (sub as f64 + 0.5) / SUBSAMPLES as f64;
                    pulse_at(bytes, (index as f64 + fraction) * period_us - start_us)
                })
                .count();
            let voltage = amplitude * on as f32 / SUBSAMPLES as f32;
            Complex::new(0.6 * voltage, 0.8 * voltage)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Df17Frame, FrameOutcome, Receiver};

    fn received(iq: &[Complex<f32>], rate_hz: f64) -> Vec<[u8; 14]> {
        let power: Vec<f32> = iq.iter().map(|z| z.norm_sqr()).collect();
        let mut receiver = Receiver::new(rate_hz).unwrap();
        let mut frames = Vec::new();
        let mut keep = |e: crate::StreamEvent| {
            if let FrameOutcome::Accepted(f) = e.outcome {
                frames.push(*f.bytes());
            }
        };
        receiver.push_power(0, &power, &mut keep).unwrap();
        receiver.finish(&mut keep);
        frames
    }

    /// Every published frame passes its CRC, and a burst of it comes back
    /// through the receiver byte for byte at both of the Airspy R2's rates.
    #[test]
    fn a_clean_burst_of_each_published_frame_is_received_at_both_r2_rates() {
        let frames = [
            IDENTIFICATION,
            POSITION_EVEN,
            POSITION_ODD,
            VELOCITY_GROUND,
            VELOCITY_AIR,
        ];
        for frame in frames {
            assert!(Df17Frame::try_from(frame.as_slice()).is_ok());
            for rate in [2_500_000.0, 10_000_000.0] {
                let pairs = (200.0 * rate / 1e6) as usize;
                let iq = iq_burst(&frame, rate, 23.3, 0.5, pairs);
                assert_eq!(received(&iq, rate), vec![frame], "{rate}");
            }
        }
    }

    /// Before its start and after its 120 µs a burst is silence.
    #[test]
    fn a_burst_is_silent_outside_its_120_microseconds() {
        let rate = 10_000_000.0;
        let iq = iq_burst(&IDENTIFICATION, rate, 10.0, 1.0, 2000);
        assert!(iq[..100].iter().all(|z| z.norm_sqr() == 0.0));
        assert!(iq[1300..].iter().all(|z| z.norm_sqr() == 0.0));
        assert!(iq[100..105]
            .iter()
            .all(|z| (z.norm_sqr() - 1.0).abs() < 1e-6));
    }
}
