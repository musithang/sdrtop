// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The CRCs whole frames end with: [`crc24`], Bluetooth Low Energy's, and
//! [`crc32`], the 802.11 frame check sequence.
//!
//! # CRC-24
//!
//! Source: Bluetooth Core Specification, Vol 6, Part B, section 3.1.1 -
//! polynomial `0x00065B`, reflected input and output, initial value
//! `0x555555` for advertising channel PDUs and test packets. A data channel
//! connection's own initial value is carried in its `CONNECT_IND`, and
//! [`crc24`] takes it.
//!
//! **Verified against an independent, authoritative catalogue, not the
//! specification restated from memory.** The CRC RevEng catalogue
//! (<https://reveng.sourceforge.io/crc-catalogue/17plus.htm>) lists this exact
//! algorithm as `CRC-24/BLE`, names the same specification section as its
//! own source, and - the part worth more than the citation - publishes a
//! check value: the CRC of the ASCII bytes `"123456789"` is `0xC25A56`.
//! `matches_the_reveng_check_value` computes that value with the algorithm
//! below and asserts the two agree. An independent party's own computed
//! answer, not a formula trusted on citation alone, is the strongest
//! verification available without a licensed copy of the specification
//! itself.
//!
//! Reflected input and output means BLE's own bit order - least-significant-
//! bit-first, the same convention `signal::ble::detect::access_address_bits`
//! already follows - is handled by reflecting the polynomial and the initial
//! value once at the top, then running an ordinary right-shifting register
//! with each byte's bits taken in the order they already are. This is the
//! standard technique for a reflected CRC (the same one that makes CRC-32's
//! well-known `0xEDB88320` the bit-reversal of its own polynomial
//! `0x04C11DB7`), not something specific to Bluetooth.
//!
//! # CRC-32
//!
//! Source: IEEE Std 802.11-2024, 9.2.4.9: that polynomial, the register
//! preset to ones, the remainder complemented. Held to the RevEng
//! catalogue's check value for `CRC-32/ISO-HDLC` (`0xCBF43926`), and to the
//! remainder the standard says a receiver is left with.

const POLY: u32 = 0x00065B;
const INIT: u32 = 0x555555;
const MASK: u32 = 0x00FF_FFFF;

/// Reverse the low 24 bits of `x`.
fn reflect24(mut x: u32) -> u32 {
    let mut r = 0u32;
    for _ in 0..24 {
        r = (r << 1) | (x & 1);
        x >>= 1;
    }
    r
}

/// CRC-24/BLE of `data`: reflected input and output, the advertising-channel
/// and test-packet initial value.
pub fn crc24_ble(data: &[u8]) -> u32 {
    crc24(data, INIT)
}

/// The same CRC from another initial value: a connection's own, which its
/// CONNECT_IND carries and every data channel PDU on it is checked under
/// (Core 5.4 Vol 6 Part B 3.1.1). `init`'s bit 0 is position 0, as the
/// specification numbers the register.
pub fn crc24(data: &[u8], init: u32) -> u32 {
    let rev_poly = reflect24(POLY);
    let mut reg = reflect24(init & MASK);
    for &byte in data {
        reg ^= byte as u32;
        for _ in 0..8 {
            if reg & 1 != 0 {
                reg = (reg >> 1) ^ rev_poly;
            } else {
                reg >>= 1;
            }
        }
    }
    reg & MASK
}

/// 802.11's CRC-32 (IEEE Std 802.11-2024, 9.2.4.9): x32 + x26 + x23 + x22 +
/// x16 + x12 + x11 + x10 + x8 + x7 + x5 + x4 + x2 + x + 1, reflected.
///
/// A CRC is sent from its highest term down, where every other field goes
/// lowest bit first (9.2.2). Reflected, the highest term is bit 0, so the
/// four octets on the air are this value's, the low one first.
pub fn crc32(data: &[u8]) -> u32 {
    let poly = 0x04C1_1DB7u32.reverse_bits();
    let mut reg = u32::MAX;
    for &byte in data {
        reg ^= byte as u32;
        for _ in 0..8 {
            reg = if reg & 1 != 0 {
                (reg >> 1) ^ poly
            } else {
                reg >> 1
            };
        }
    }
    !reg
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalogue's own check value. If this passes, the polynomial, the
    /// initial value and the reflection are all right at once - a wrong
    /// value in any of the three would move this number.
    #[test]
    fn matches_the_reveng_check_value() {
        assert_eq!(crc24_ble(b"123456789"), 0xC2_5A56);
    }

    /// The RevEng catalogue's CRC-32/ISO-HDLC check value.
    #[test]
    fn crc32_matches_the_reveng_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    /// 802.11's own receiver (9.2.4.9): run over the fields and their FCS,
    /// the register ends on one value whatever the frame. The standard
    /// prints it as x31 + x30 + x26 + x25 + x24 + x18 + x15 + x14 + x12 +
    /// x11 + x10 + x8 + x6 + x5 + x4 + x3 + x + 1, 0xC704DD7B.
    #[test]
    fn a_frame_and_its_fcs_leave_the_standards_remainder() {
        for data in [&b"beacon"[..], b"", b"another frame"] {
            let mut whole = data.to_vec();
            whole.extend(crc32(data).to_le_bytes());
            assert_eq!(!crc32(&whole), 0xC704_DD7Bu32.reverse_bits());
        }
    }

    /// The result never exceeds 24 bits, on an input long enough that a
    /// missing mask would show up as a wider number.
    #[test]
    fn the_result_stays_within_twenty_four_bits() {
        let data = [0xFFu8; 64];
        assert!(crc24_ble(&data) <= 0x00FF_FFFF);
    }

    /// One changed bit changes the check - the cheap sanity a degenerate
    /// (always-zero-feedback, or similar) implementation would fail.
    #[test]
    fn a_single_changed_byte_changes_the_result() {
        let a = crc24_ble(b"advertising channel PDU");
        let b = crc24_ble(b"advertising channel PDX");
        assert_ne!(a, b);
    }

    /// With the advertising init, the general form is the advertising one;
    /// another init moves the result.
    #[test]
    fn the_general_form_takes_the_link_init() {
        for data in [&b"123456789"[..], b"", b"advertising channel PDU"] {
            assert_eq!(crc24(data, 0x55_5555), crc24_ble(data));
        }
        assert_ne!(crc24(b"123456789", 0x3a_5b7c), crc24_ble(b"123456789"));
    }

    /// The empty message still produces a value - the initial value alone,
    /// reflected - rather than panicking on a zero-length slice.
    #[test]
    fn the_empty_message_does_not_panic() {
        assert_eq!(crc24_ble(&[]), reflect24(INIT));
    }
}
