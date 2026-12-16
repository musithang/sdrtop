// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The NCDXF/IARU International Beacon Project: eighteen beacons round the
//! world taking turns on five frequencies, so a listener who knows the time
//! knows which beacon is sending, and what was heard of it says which way
//! the band is open.
//!
//! The rotation, as the Northern California DX Foundation publishes it: each
//! beacon sends for 10 seconds on 14.100, then 18.110, 21.150, 24.930 and
//! 28.200 MHz in turn; the eighteen follow one another, so the cycle is three
//! minutes, and it begins with 4U1UN on 14.100 MHz at the top of every hour
//! (00:00, 00:03, ... UTC). Each turn is the call sign in Morse at 22 words a
//! minute, then four dashes of one second, at 100, 10, 1 and 0.1 watts.
//!
//! **A schedule, so only as good as the clock.** Which beacon is sending is
//! worked out from the time; the screen checks the computer's clock against
//! when the keying is heard to start before it names one.

/// A beacon of the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beacon {
    pub call: &'static str,
    /// Where it stands, as short as a column allows.
    pub place: &'static str,
}

const fn b(call: &'static str, place: &'static str) -> Beacon {
    Beacon { call, place }
}

/// The eighteen, in the order they send.
pub const BEACONS: [Beacon; 18] = [
    b("4U1UN", "New York"),
    b("VE8AT", "Nunavut"),
    b("W6WX", "California"),
    b("KH6RS", "Hawaii"),
    b("ZL6B", "New Zealand"),
    b("VK6RBP", "W Australia"),
    b("JA2IGY", "Japan"),
    b("RR9O", "Siberia"),
    b("VR2B", "Hong Kong"),
    b("4S7B", "Sri Lanka"),
    b("ZS6DN", "S Africa"),
    b("5Z4B", "Kenya"),
    b("4X6TU", "Israel"),
    b("OH2B", "Finland"),
    b("CS3B", "Madeira"),
    b("LU4AA", "Argentina"),
    b("OA4B", "Peru"),
    b("YV5B", "Venezuela"),
];

/// The five frequencies, in the order a beacon visits them, Hz.
pub const FREQS_HZ: [u64; 5] = [14_100_000, 18_110_000, 21_150_000, 24_930_000, 28_200_000];

/// How long each beacon sends, seconds.
pub const SLOT_S: i64 = 10;

/// Which beacon is sending on `freq_hz` at `utc_s` (Unix seconds), and when
/// its turn began; None off the five frequencies.
pub fn sending(freq_hz: u64, utc_s: i64) -> Option<(usize, i64)> {
    let band = FREQS_HZ.iter().position(|&f| f == freq_hz)? as i64;
    let n = BEACONS.len() as i64;
    let slot = utc_s.div_euclid(SLOT_S);
    let beacon = (slot - band).rem_euclid(n) as usize;
    Some((beacon, slot * SLOT_S))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_u_one_un_opens_the_cycle() {
        assert_eq!(sending(14_100_000, 0), Some((0, 0)));
        assert_eq!(sending(14_100_000, 9), Some((0, 0)));
        assert_eq!(sending(14_100_000, 10), Some((1, 10)));
    }

    #[test]
    fn the_next_band_hears_the_previous_slot() {
        assert_eq!(sending(18_110_000, 10), Some((0, 10)));
        assert_eq!(sending(28_200_000, 40), Some((0, 40)));
        assert_eq!(sending(18_110_000, 0), Some((17, 0)));
    }

    #[test]
    fn the_cycle_is_three_minutes() {
        for t in [0, 37, 95, 3599] {
            assert_eq!(
                sending(21_150_000, t).map(|s| s.0),
                sending(21_150_000, t + 180).map(|s| s.0)
            );
        }
    }

    #[test]
    fn vr2b_sends_at_thirteen_forty_twenty() {
        let t = 13 * 3600 + 40 * 60 + 20;
        let (i, start) = sending(14_100_000, t).unwrap();
        assert_eq!(BEACONS[i].call, "VR2B");
        assert_eq!(start, t);
    }

    #[test]
    fn an_odd_frequency_has_no_beacon() {
        assert_eq!(sending(14_101_000, 0), None);
        assert_eq!(sending(7_100_000, 0), None);
    }
}
