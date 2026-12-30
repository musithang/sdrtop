// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What a satellite says of itself in a ring call: 63 bits.

/// What the position in a call is the position of. Calls alternate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// The satellite itself.
    Satellite,
    /// The place on the ground this beam points at.
    Ground,
}

/// The part of a ring call that is addressed to everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingCall {
    /// Iridium's own number for the satellite, 0 to 127. Not its name.
    pub satellite: u8,
    /// The beam the call was sent down, 0 to 47 in use.
    pub beam: u8,
    /// From the Earth's centre, turning with it, in steps of 4 km: towards
    /// 0 E on the equator, 90 E on the equator, and the north pole.
    pub xyz: [i16; 3],
    /// Steps of 90 ms until this beam is called again; 48 as a rule.
    pub interval: u8,
    /// Which of two slots the beam's broadcast channel uses.
    pub slot: bool,
    /// A bit whose meaning is not known.
    pub unknown: bool,
    /// The sub-band of the beam's broadcast channel.
    pub broadcast_sub_band: u8,
}

/// Kilometres in one step of a coordinate.
const STEP_KM: f64 = 4.0;

impl RingCall {
    /// The fields of three blocks of 21 bits. `None` where the position is at
    /// neither the height the satellites fly nor the ground: bits that met
    /// every check of the code by chance and say nothing true.
    pub fn from_info(blocks: [u32; 3]) -> Option<Self> {
        let all = blocks
            .iter()
            .fold(0u64, |a, b| a << 21 | (*b as u64 & 0x1F_FFFF));
        let take = |from: u32, bits: u32| (all >> (63 - from - bits) & ((1 << bits) - 1)) as i16;
        let axis = |from| take(from + 1, 11) - (take(from, 1) << 11);
        let call = Self {
            satellite: take(0, 7) as u8,
            beam: take(7, 6) as u8,
            xyz: [axis(13), axis(25), axis(37)],
            interval: take(49, 7) as u8,
            slot: take(56, 1) == 1,
            unknown: take(57, 1) == 1,
            broadcast_sub_band: take(58, 5) as u8,
        };
        call.place().map(|_| call)
    }

    /// The same three blocks again.
    pub fn info(&self) -> [u32; 3] {
        let mut all = 0u64;
        let mut put = |v: i16, bits: u32| all = all << bits | (v as u64 & ((1 << bits) - 1));
        put(self.satellite as i16, 7);
        put(self.beam as i16, 6);
        for v in self.xyz {
            put(v, 12);
        }
        put(self.interval as i16, 7);
        put(self.slot as i16, 1);
        put(self.unknown as i16, 1);
        put(self.broadcast_sub_band as i16, 5);
        [42, 21, 0].map(|s| (all >> s) as u32 & 0x1F_FFFF)
    }

    /// Kilometres from the Earth's centre.
    pub fn radius_km(&self) -> f64 {
        let [x, y, z] = self.xyz.map(f64::from);
        STEP_KM * (x * x + y * y + z * z).sqrt()
    }

    fn place(&self) -> Option<Position> {
        match self.radius_km() {
            r if (7050.0..7250.0).contains(&r) => Some(Position::Satellite),
            r if (6330.0..6410.0).contains(&r) => Some(Position::Ground),
            _ => None,
        }
    }

    /// Whose position this is.
    pub fn position(&self) -> Position {
        self.place().unwrap_or(Position::Ground)
    }

    /// Degrees north **as seen from the Earth's centre**. A map's latitude is
    /// up to 0.19 degrees more; taking one for the other is a 21 km error.
    pub fn latitude_geocentric(&self) -> f64 {
        let [x, y, z] = self.xyz.map(f64::from);
        z.atan2(x.hypot(y)).to_degrees()
    }

    /// Degrees east.
    pub fn longitude(&self) -> f64 {
        (self.xyz[1] as f64).atan2(self.xyz[0] as f64).to_degrees()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const FLYING: RingCall = RingCall {
        satellite: 99,
        beam: 19,
        xyz: [1372, 1116, 271],
        interval: 48,
        slot: false,
        unknown: false,
        broadcast_sub_band: 7,
    };

    /// The place and height the publishers of the Doha recording list for
    /// satellite 99's first call, from the coordinates it sent.
    #[test]
    fn a_satellites_coordinates_are_the_listed_place() {
        assert!((FLYING.latitude_geocentric() - 8.71).abs() < 0.02);
        assert!((FLYING.longitude() - 39.13).abs() < 0.02);
        assert!((FLYING.radius_km() - 7157.0).abs() < 4.0);
        assert_eq!(FLYING.position(), Position::Satellite);
    }

    #[test]
    fn a_call_comes_back_from_its_bits() {
        let ground = RingCall {
            xyz: [-1210, 700, -756],
            beam: 47,
            slot: true,
            unknown: true,
            broadcast_sub_band: 31,
            ..FLYING
        };
        assert_eq!(ground.position(), Position::Ground);
        for call in [FLYING, ground] {
            assert_eq!(RingCall::from_info(call.info()), Some(call));
        }
    }

    #[test]
    fn a_position_nothing_can_be_at_is_no_call() {
        let lost = RingCall {
            xyz: [900, 900, 900],
            ..FLYING
        };
        assert_eq!(RingCall::from_info(lost.info()), None);
        assert_eq!(RingCall::from_info([0; 3]), None);
    }
}
