// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What a beam says to every telephone under it: 84 bits.
//!
//! **It ends where the answers begin.** After these come the answers to
//! single telephones that asked for a channel. Those symbols are never
//! demodulated, and no type here has a place for them.

/// The part of a broadcast that is addressed to everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broadcast {
    /// Iridium's own number for the satellite, as in its ring calls.
    pub satellite: u8,
    /// The beam it was sent down, 0 to 47.
    pub beam: u8,
    /// Which of two slots of the frame it was sent in.
    pub slot: bool,
    /// The satellite takes no new callers.
    pub blocked: bool,
    /// Which of the sixteen classes of telephone may call, a bit each.
    pub classes: u16,
    /// The sub-band they are to ask on, 1 to 30.
    pub sub_band: u8,
    /// And the channels there, as sent: how it counts them is not known.
    pub channels: u8,
    pub says: Says,
}

/// The one thing more a broadcast says; they take turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    /// The highest power a telephone may use, as sent. The unit is not known.
    Power(u8),
    /// Frames of 90 ms since a zero that Iridium moves now and then.
    Time(u32),
    /// When the numbers given to telephones run out, counted the same way.
    Expiry(u32),
    /// Something else, by its number.
    Other(u8),
}

impl Broadcast {
    /// The fields of four blocks of 21 bits. `None` for a beam or a sub-band
    /// there is none of.
    pub fn from_info(blocks: [u32; 4]) -> Option<Self> {
        let half = |a: u32, b: u32| (a as u64 & 0x1F_FFFF) << 21 | (b as u64 & 0x1F_FFFF);
        let (first, second) = (half(blocks[0], blocks[1]), half(blocks[2], blocks[3]));
        let take = |half: u64, from: u32, bits: u32| {
            (half >> (42 - from - bits) & ((1 << bits) - 1)) as u32
        };
        let says = match take(second, 0, 6) as u8 {
            0 => Says::Power(take(second, 36, 6) as u8),
            1 => Says::Time(take(second, 10, 32)),
            2 => Says::Expiry(take(second, 10, 32)),
            kind => Says::Other(kind),
        };
        let read = Self {
            satellite: take(first, 0, 7) as u8,
            beam: take(first, 7, 6) as u8,
            slot: take(first, 14, 1) == 1,
            blocked: take(first, 15, 1) == 1,
            classes: take(first, 16, 16) as u16,
            sub_band: take(first, 32, 5) as u8,
            channels: take(first, 37, 3) as u8,
            says,
        };
        (read.beam < 48 && (1..=30).contains(&read.sub_band)).then_some(read)
    }

    /// The four blocks again, with zeros for the bits nobody knows.
    pub fn info(&self) -> [u32; 4] {
        let first = (self.satellite as u64 & 0x7F) << 35
            | (self.beam as u64 & 0x3F) << 29
            | (self.slot as u64) << 27
            | (self.blocked as u64) << 26
            | (self.classes as u64) << 10
            | (self.sub_band as u64 & 0x1F) << 5
            | (self.channels as u64 & 7) << 2;
        let second = match self.says {
            Says::Power(p) => p as u64 & 0x3F,
            Says::Time(n) => 1 << 36 | n as u64,
            Says::Expiry(n) => 2 << 36 | n as u64,
            Says::Other(kind) => (kind as u64 & 0x3F) << 36,
        };
        let low = |v: u64| v as u32 & 0x1F_FFFF;
        [low(first >> 21), low(first), low(second >> 21), low(second)]
    }
}

/// The lower and upper edge of a sub-band, in hertz. `None` for one there is
/// none of.
pub fn sub_band_hz(sub_band: u8) -> Option<(f64, f64)> {
    const LOWEST_HZ: f64 = 1_616e6;
    const WIDE_HZ: f64 = 1e7 / 30.0;
    (1..=30).contains(&sub_band).then(|| {
        let low = LOWEST_HZ + WIDE_HZ * (sub_band as f64 - 1.0);
        (low, low + WIDE_HZ)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::BROADCAST_A;

    #[test]
    fn a_broadcast_comes_back_from_its_bits() {
        let full = Broadcast {
            satellite: 127,
            beam: 47,
            slot: true,
            blocked: true,
            classes: 0xA5C3,
            sub_band: 30,
            channels: 7,
            says: Says::Time(u32::MAX),
        };
        let says = [
            Says::Time(643_975_381),
            Says::Expiry(32_768),
            Says::Power(20),
            Says::Other(4),
        ];
        for b in says
            .map(|says| Broadcast {
                says,
                ..BROADCAST_A
            })
            .into_iter()
            .chain([full])
        {
            assert_eq!(Broadcast::from_info(b.info()), Some(b));
        }
    }

    #[test]
    fn a_beam_or_a_sub_band_there_is_none_of_is_no_broadcast() {
        let no_beam = Broadcast {
            beam: 48,
            ..BROADCAST_A
        };
        let no_band = Broadcast {
            sub_band: 31,
            ..BROADCAST_A
        };
        for info in [no_beam.info(), no_band.info(), [0; 4]] {
            assert_eq!(Broadcast::from_info(info), None);
        }
    }

    #[test]
    fn the_ring_channel_lies_above_sub_band_30() {
        let (_, top) = sub_band_hz(30).unwrap();
        assert!((top - 1_626e6).abs() < 1.0);
        // The seventh channel above it, each 41.67 kHz wide.
        assert!((crate::RING_CHANNEL_HZ - top - 6.5 * 1e7 / 240.0).abs() < 1.0);
        assert_eq!((sub_band_hz(0), sub_band_hz(31)), (None, None));
    }
}
