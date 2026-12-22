// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A DSSS transmitter for the tests, built as clauses 15 and 16 build one:
//! the preamble and header scrambled, DBPSK or DQPSK, each symbol spread
//! by the Barker chips.

use num_complex::Complex;

use super::chips::chips;
use super::header::{bits, scramble, Header, Preamble, Rate, LONG_SFD, SHORT_SFD};
use monas_dsp::code::crc::crc32;

/// A frame's symbols: the preamble and `header` as `preamble` sends them,
/// then `data` DBPSK symbols of random data standing in for the PSDU.
pub fn symbols(
    preamble: Preamble,
    header: &Header,
    data: usize,
    rng: &mut monas_dsp::testkit::Rng,
) -> Vec<Complex<f64>> {
    let data: Vec<bool> = (0..data).map(|_| rng.next_u64() & 1 == 1).collect();
    modulated(preamble, header, &data, false)
}

/// The preamble, `header` and then `data`, in transmit order, scrambled as
/// one run and turned into symbols: `data` at 2 Mb/s where `dqpsk`, at
/// 1 Mb/s otherwise.
fn modulated(preamble: Preamble, header: &Header, data: &[bool], dqpsk: bool) -> Vec<Complex<f64>> {
    let (sync, sfd, seed) = match preamble {
        Preamble::Long => (
            true,
            LONG_SFD,
            [true, true, false, true, true, false, false],
        ),
        Preamble::Short => (
            false,
            SHORT_SFD,
            [false, false, true, true, false, true, true],
        ),
    };
    let sync_len = if sync { 128 } else { 56 };
    let mut plain: Vec<bool> = vec![sync; sync_len];
    plain.extend(sfd);
    plain.extend(bits(header));
    plain.extend(data);
    let sent = scramble(&plain, seed);
    let header_at = sync_len + 16;
    let data_at = header_at + 48;
    let mut phase = 0.0f64;
    let mut out = Vec::new();
    let mut i = 0;
    while i < sent.len() {
        let pair = if i < data_at {
            preamble == Preamble::Short && i >= header_at
        } else {
            dqpsk
        };
        if pair {
            // Dibits d0 d1, d0 first: 00 0, 01 pi/2, 11 pi, 10 -pi/2
            // (Table 15-8).
            phase += match (sent[i], sent[i + 1]) {
                (false, false) => 0.0,
                (false, true) => std::f64::consts::FRAC_PI_2,
                (true, true) => std::f64::consts::PI,
                (true, false) => -std::f64::consts::FRAC_PI_2,
            };
            i += 2;
        } else {
            if sent[i] {
                phase += std::f64::consts::PI;
            }
            i += 1;
        }
        out.push(Complex::from_polar(1.0, phase));
    }
    out
}

/// A beacon's MPDU without its FCS (9.3.3.1, Table 9-62): to everyone, from
/// `bssid`, its elements the SSID and the 802.11b rates.
pub fn beacon(bssid: [u8; 6], ssid: &[u8], interval_tu: u16) -> Vec<u8> {
    let mut b = vec![0x80, 0, 0, 0];
    b.extend([0xff; 6]);
    b.extend(bssid);
    b.extend(bssid);
    b.extend([0, 0]); // Sequence Control
    b.extend([0; 8]); // Timestamp
    b.extend(interval_tu.to_le_bytes());
    b.extend([1, 0]); // Capability Information: an ESS
    b.extend([0, ssid.len() as u8]);
    b.extend(ssid);
    b.extend([1, 4, 0x82, 0x84, 0x8b, 0x96]); // 1, 2, 5.5, 11 Mb/s, all basic
    b
}

/// `mpdu` with its frame check sequence after it (9.2.4.9): a PSDU.
pub fn with_fcs(mpdu: &[u8]) -> Vec<u8> {
    let mut psdu = mpdu.to_vec();
    psdu.extend(crc32(mpdu).to_le_bytes());
    psdu
}

/// A frame carrying `psdu` at `rate`, 1 or 2 Mb/s, as [`frame`] gives one:
/// each octet lowest bit first (9.2.2), modulated at its own rate from its
/// first symbol (15.3.5).
pub fn frame_of(preamble: Preamble, rate: Rate, psdu: &[u8], pad: usize) -> Vec<Complex<f64>> {
    chips(&symbols_of(preamble, rate, psdu), pad, true)
}

/// The phases of [`frame_of`]'s symbols, in quarter turns, 0 to 3.
pub fn quarters_of(preamble: Preamble, rate: Rate, psdu: &[u8]) -> Vec<u8> {
    symbols_of(preamble, rate, psdu)
        .iter()
        .map(|z| (z.arg() / std::f64::consts::FRAC_PI_2).round() as i32 as u8 & 3)
        .collect()
}

fn symbols_of(preamble: Preamble, rate: Rate, psdu: &[u8]) -> Vec<Complex<f64>> {
    let us_per_octet = match rate {
        Rate::M1 => 8,
        Rate::M2 => 4,
        Rate::M5_5 | Rate::M11 => panic!("CCK is not built here"),
    };
    let header = Header {
        rate,
        locked: true,
        extension: false,
        length_us: (psdu.len() * us_per_octet) as u16,
    };
    let data: Vec<bool> = psdu
        .iter()
        .flat_map(|o| (0..8).map(move |i| o >> i & 1 == 1))
        .collect();
    modulated(preamble, &header, &data, rate == Rate::M2)
}

/// The frame at 20 Msps through our capture's +-10 MHz, with `pad`
/// symbols of silence either side.
pub fn frame(
    preamble: Preamble,
    header: &Header,
    data: usize,
    pad: usize,
    rng: &mut monas_dsp::testkit::Rng,
) -> Vec<Complex<f64>> {
    chips(&symbols(preamble, header, data, rng), pad, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The PSDU takes the time its header says, at both rates.
    #[test]
    fn a_frame_of_octets_lasts_its_length() {
        let psdu = with_fcs(&[0x55; 60]);
        for (rate, us) in [(Rate::M1, 512), (Rate::M2, 256)] {
            let f = frame_of(Preamble::Long, rate, &psdu, 0);
            assert_eq!(f.len(), 20 * (192 + us));
        }
    }
}
