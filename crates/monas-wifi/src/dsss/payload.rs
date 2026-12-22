// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A DSSS frame's DATA at 1 and 2 Mb/s, read to octets and checked by the
//! frame check sequence they end with.
//!
//! **Only checked octets leave here.** A bit read wrong and a bit read right
//! look the same; the FCS is what tells them apart, so a frame that fails it
//! gives its fault and none of its octets.
//!
//! **The timing follows the frame.** The header's timing is good to the
//! sample where the header is, but the two clocks may be 25 ppm off each
//! (15.4.5.7): 50 ppm walks a sample a millisecond, and the longest frame
//! read here lasts nearly nineteen. So every [`BLOCK`] symbols the matched filter is
//! tried a sample early and a sample late, and the timing goes where it
//! hears most. That asks nothing of the carrier, so a transmitter whose two
//! clocks are not locked is followed as well.
//!
//! **2 Mb/s is held to the standard's tables by synthetic frames only**: the
//! recordings it was tried on carried none.

use num_complex::Complex;

use super::chips::SYMBOL;
use super::header::{Descrambler, Preamble, Rate};
use super::receive::{despread, dibit, Read};
use monas_dsp::code::crc::crc32;

/// Why a PSDU was not accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Its octets do not answer to the check sequence they end with.
    Fcs,
}

/// A frame's DATA, its FCS passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// The octets, without the FCS.
    pub octets: Vec<u8>,
    /// Each symbol's phase in quarter turns, 0 to 3, against the first's:
    /// the header's last [`LEAD`] symbols, then the PSDU's.
    pub quarters: Vec<u8>,
}

/// The longest PSDU read, the longest a management frame has: a body of 2304 octets (Table
/// 9-34), its header of 24 with an HT Control of 4, and an FCS of 4 (Figure
/// 9-128). A data frame may be longer, up to the PHY's 4095 octets (Table
/// 15-5), and is then not read: it would be held for up to 33 ms, and it is
/// the beacons that are wanted.
pub const MAX_OCTETS: u32 = 2304 + 28 + 4;

/// The shortest: an Ack, 10 octets and its FCS (9.3.1.4).
const MIN_OCTETS: u32 = 10 + 4;

/// Header symbols read again before the PSDU: their products are the seven
/// bits the descrambler has to have seen (15.3.4).
pub(super) const LEAD: usize = 8;

/// Symbols between two looks at the timing: long enough that noise seldom
/// moves it, short enough that 100 ppm walks an eighth of a sample.
const BLOCK: usize = 64;

/// What of a frame is read.
struct Plan {
    rate: Rate,
    preamble: Preamble,
    octets: usize,
    /// The stream pair the lead's first symbol starts on.
    first: u64,
    /// The lead's symbols and the PSDU's.
    symbols: usize,
    /// Samples kept either side for the timing to walk in.
    margin: usize,
}

fn plan(frame: &Read) -> Option<Plan> {
    let header = frame.header.ok().filter(|_| frame.shift_mhz == 0)?;
    let (us_per_octet, bits_a_symbol) = match header.rate {
        Rate::M1 => (8, 1),
        Rate::M2 => (4, 2),
        Rate::M5_5 | Rate::M11 => return None,
    };
    let octets = header.octets();
    let whole = octets * us_per_octet == header.length_us as u32;
    if !whole || !(MIN_OCTETS..=MAX_OCTETS).contains(&octets) {
        return None;
    }
    let symbols = LEAD + octets as usize * 8 / bits_a_symbol;
    let before = frame.preamble.us() as usize - LEAD;
    Some(Plan {
        rate: header.rate,
        preamble: frame.preamble,
        octets: octets as usize,
        first: frame.start.checked_add((SYMBOL * before) as u64)?,
        symbols,
        margin: 2 + SYMBOL * symbols / 10_000,
    })
}

/// The stretch [`read`] needs: its first stream pair and its length. `None`
/// for a frame it does not read: a header refused, another channel's, one at
/// 5.5 or 11 Mb/s, one whose LENGTH is no whole number of octets, or one
/// shorter than any frame or longer than [`MAX_OCTETS`].
pub fn needs(frame: &Read) -> Option<(u64, usize)> {
    let p = plan(frame)?;
    let from = p.first.checked_sub(p.margin as u64)?;
    Some((from, SYMBOL * p.symbols + 2 * p.margin))
}

/// How many symbols [`Data::quarters`] has for `frame`, and the samples
/// [`needs`] keeps before the first of them.
pub(super) fn lead_and_psdu(frame: &Read) -> Option<(usize, usize)> {
    plan(frame).map(|p| (p.symbols, p.margin))
}

/// The DATA of `frame`, whose header was read before.
/// `None` where [`needs`] gives no stretch or `samples`, which start at
/// stream pair `first_pair`, do not hold it.
pub fn read(
    samples: &[Complex<f32>],
    first_pair: u64,
    frame: &Read,
) -> Option<Result<Data, Fault>> {
    let p = plan(frame)?;
    let (from, len) = needs(frame)?;
    let held = usize::try_from(from.checked_sub(first_pair)?).ok()?;
    let x = samples.get(held..held.checked_add(len)?)?;

    // The carrier's turn over a symbol, taken off every product.
    let turn = Complex::from_polar(1.0, -std::f64::consts::TAU * frame.offset_hz.value() * 1e-6);
    let heard = |at: usize| despread(x, at, 0).0;
    // How far into `x` symbol 0 sits: the margin, and the walk since.
    let mut lead_at = p.margin;
    let mut last: Option<Complex<f64>> = None;
    let mut descrambler = Descrambler::default();
    let mut psdu = vec![0u8; p.octets];
    let mut bit = 0;
    let mut quarters = Vec::with_capacity(p.symbols);
    quarters.push(0);
    for block in (0..p.symbols).step_by(BLOCK) {
        let block = block..(block + BLOCK).min(p.symbols);
        let power = |lead_at: usize| -> f64 {
            block
                .clone()
                .map(|k| heard(lead_at + SYMBOL * k).norm_sqr())
                .sum()
        };
        // Never out of the stretch, whatever noise says.
        let mut best = (lead_at, power(lead_at));
        for to in [lead_at - 1, lead_at + 1] {
            if (1..2 * p.margin).contains(&to) {
                let heard = power(to);
                if heard > best.1 {
                    best = (to, heard);
                }
            }
        }
        lead_at = best.0;
        for k in block {
            let now = heard(lead_at + SYMBOL * k);
            let Some(before) = last.replace(now) else {
                continue;
            };
            let z = now * before.conj() * turn;
            let in_psdu = k >= LEAD;
            let pair = if in_psdu {
                p.rate == Rate::M2
            } else {
                p.preamble == Preamble::Short
            };
            let (first, second) = if pair {
                let (d0, d1) = dibit(z);
                (d0, Some(d1))
            } else {
                (z.re < 0.0, None)
            };
            let turned = match (first, second) {
                (d0, None) => 2 * d0 as u8,
                (false, Some(d1)) => d1 as u8,
                (true, Some(d1)) => 3 - d1 as u8,
            };
            quarters.push((quarters[k - 1] + turned) & 3);
            for sent in std::iter::once(first).chain(second) {
                let plain = descrambler.bit(sent);
                if in_psdu {
                    // An octet goes out lowest bit first (9.2.2).
                    psdu[bit / 8] |= (plain as u8) << (bit % 8);
                    bit += 1;
                }
            }
        }
    }

    let fields = p.octets - 4;
    let fcs = crc32(&psdu[..fields]).to_le_bytes();
    let good = psdu[fields..] == fcs;
    psdu.truncate(fields);
    Some(if good {
        Ok(Data {
            octets: psdu,
            quarters,
        })
    } else {
        Err(Fault::Fcs)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsss::header::{Fault as HeaderFault, Header};
    use crate::dsss::receive::{examine, SyncDetector, Verdict};
    use crate::dsss::transmit::{frame_of, quarters_of, with_fcs};
    use monas_dsp::testkit::Rng;

    /// `psdu` on the air: 700 samples into noise `snr_db` below it a
    /// sample, `offset_hz` off, its clock `ppm` slower than ours.
    fn sent(
        (preamble, rate): (Preamble, Rate),
        psdu: &[u8],
        snr_db: f64,
        offset_hz: f64,
        ppm: f64,
        seed: u64,
    ) -> Vec<Complex<f32>> {
        let f = frame_of(preamble, rate, psdu, 4);
        let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
        let mut x = Rng::new(seed).noise(f.len() + 6_000, 10f64.powf(-snr_db / 10.0));
        let turn = std::f64::consts::TAU * offset_hz / 20e6;
        for (n, o) in x[700..].iter_mut().enumerate() {
            // Between two samples, on the straight line between them.
            let at = n as f64 * (1.0 + ppm * 1e-6);
            let (i, part) = (at as usize, at.fract());
            let Some(pair) = f.get(i..i + 2) else { break };
            let z = (pair[0] * (1.0 - part) + pair[1] * part) / power.sqrt();
            let z = z * Complex::from_polar(1.0, turn * n as f64);
            *o += Complex::new(z.re as f32, z.im as f32);
        }
        x
    }

    /// The first frame's header, as the receive chain reads it.
    fn header_of(x: &[Complex<f32>]) -> Read {
        let mut d = SyncDetector::new();
        let found = x
            .chunks(4096)
            .enumerate()
            .flat_map(|(i, b)| d.push((i * 4096) as u64, b))
            .next()
            .expect("a SYNC");
        match examine(x, 0, &found) {
            Some(Verdict::Frame(r)) => r,
            other => panic!("{other:?}"),
        }
    }

    /// The octets alone of what is read.
    fn octets_of(x: &[Complex<f32>], first: u64, r: &Read) -> Option<Result<Vec<u8>, Fault>> {
        Some(read(x, first, r)?.map(|d| d.octets))
    }

    fn octets(n: usize, seed: u64) -> Vec<u8> {
        let mut rng = Rng::new(seed);
        (0..n).map(|_| rng.next_u64() as u8).collect()
    }

    const LONG_1: (Preamble, Rate) = (Preamble::Long, Rate::M1);

    #[test]
    fn octets_go_round_at_both_rates_and_preambles() {
        let mpdu = octets(200, 1);
        for how in [
            LONG_1,
            (Preamble::Long, Rate::M2),
            (Preamble::Short, Rate::M2),
        ] {
            let x = sent(how, &with_fcs(&mpdu), 15.0, 60e3, 0.0, 2);
            assert_eq!(
                octets_of(&x, 0, &header_of(&x)),
                Some(Ok(mpdu.clone())),
                "{how:?}"
            );
        }
    }

    /// What was decided is what was sent, symbol by symbol, up to the first
    /// one's phase, which no receiver can know.
    #[test]
    fn the_symbols_are_the_ones_sent() {
        let psdu = with_fcs(&octets(200, 15));
        for (preamble, rate) in [
            LONG_1,
            (Preamble::Long, Rate::M2),
            (Preamble::Short, Rate::M2),
        ] {
            let x = sent((preamble, rate), &psdu, 15.0, 60e3, 0.0, 16);
            let got = read(&x, 0, &header_of(&x)).expect("held").expect("FCS");
            let all = quarters_of(preamble, rate, &psdu);
            let from = &all[preamble.us() as usize - LEAD..];
            let sent: Vec<u8> = from.iter().map(|q| (q + 4 - from[0]) & 3).collect();
            assert_eq!(got.quarters, sent, "{preamble:?} {rate:?}");
        }
    }

    /// The longest frame read, from a clock as far from ours as two at their
    /// limits can be, either way: 18 samples from its start to its end.
    #[test]
    fn a_long_frame_from_a_far_clock_is_read() {
        let mpdu = octets(MAX_OCTETS as usize - 4, 3);
        for ppm in [50.0, -50.0] {
            let x = sent(LONG_1, &with_fcs(&mpdu), 15.0, 60e3, ppm, 4);
            assert!(
                octets_of(&x, 0, &header_of(&x)) == Some(Ok(mpdu.clone())),
                "{ppm}"
            );
        }
    }

    /// At 2 Mb/s a timing left behind turns quarter turns into others.
    #[test]
    fn a_far_clock_is_followed_at_2_mb_s() {
        let mpdu = octets(1_500, 11);
        for ppm in [50.0, -50.0] {
            let how = (Preamble::Long, Rate::M2);
            let x = sent(how, &with_fcs(&mpdu), 15.0, 60e3, ppm, 12);
            assert!(
                octets_of(&x, 0, &header_of(&x)) == Some(Ok(mpdu.clone())),
                "{ppm}"
            );
        }
    }

    /// A frame that faded out under its header leaves noise to follow, which
    /// leads anywhere: never out of the samples held.
    #[test]
    fn noise_never_leads_the_timing_out_of_the_stretch() {
        let x = sent(LONG_1, &with_fcs(&octets(270, 13)), 15.0, 0.0, 0.0, 14);
        let r = header_of(&x);
        let (from, len) = needs(&r).expect("read");
        for seed in 0..50 {
            let noise = Rng::new(seed).noise(len, 1.0);
            assert_eq!(read(&noise, from, &r), Some(Err(Fault::Fcs)), "{seed}");
        }
    }

    #[test]
    fn one_wrong_bit_fails_the_fcs() {
        let mut psdu = with_fcs(&octets(200, 5));
        psdu[77] ^= 0x10;
        let x = sent(LONG_1, &psdu, 15.0, 0.0, 0.0, 6);
        assert_eq!(read(&x, 0, &header_of(&x)), Some(Err(Fault::Fcs)));
    }

    /// Too early is not wrong: a frame whose end is still to come is not
    /// one that failed.
    #[test]
    fn a_frame_not_held_to_its_end_is_not_a_failed_one() {
        let mpdu = octets(60, 7);
        let x = sent(LONG_1, &with_fcs(&mpdu), 15.0, 0.0, 0.0, 8);
        let r = header_of(&x);
        let (from, len) = needs(&r).expect("read");
        let held = &x[from as usize..from as usize + len];
        assert_eq!(octets_of(held, from, &r), Some(Ok(mpdu)));
        assert_eq!(read(&held[..len - 1], from, &r), None);
        assert_eq!(read(&held[1..], from + 1, &r), None);
    }

    #[test]
    fn what_is_not_read_says_so_before_it_is_waited_for() {
        let x = sent(LONG_1, &with_fcs(&octets(60, 9)), 15.0, 0.0, 0.0, 10);
        let good = header_of(&x);
        assert!(needs(&good).is_some());
        let saying = |rate, length_us| Read {
            header: Ok(Header {
                rate,
                locked: true,
                extension: false,
                length_us,
            }),
            ..good
        };
        let max = 8 * MAX_OCTETS as u16;
        assert!(needs(&saying(Rate::M1, 8 * 14)).is_some());
        assert!(needs(&saying(Rate::M1, max)).is_some());
        for refused in [
            Read {
                shift_mhz: 5,
                ..good
            },
            Read {
                header: Err(HeaderFault::Crc),
                ..good
            },
            saying(Rate::M5_5, 500),
            saying(Rate::M11, 500),
            saying(Rate::M1, 8 * 13),
            saying(Rate::M1, max + 8),
            // Half an octet over a whole number of them.
            saying(Rate::M1, 8 * 60 + 4),
        ] {
            assert_eq!(needs(&refused), None, "{refused:?}");
            assert_eq!(read(&x, 0, &refused), None);
        }
    }
}
