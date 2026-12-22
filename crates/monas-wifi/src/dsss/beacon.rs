// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What a beacon says of its network: its address, its name and how often it
//! is sent.
//!
//! Read from octets whose frame check sequence passed ([`super::payload`]),
//! and still not trusted: a body whose elements run past its end is no
//! beacon, whoever sent it.

/// A network, as its beacon gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beacon {
    /// The BSSID, Address 3 of a management frame (9.3.3.1), in the order
    /// it is sent and written.
    pub bssid: [u8; 6],
    /// The SSID's octets as sent, which the standard does not promise are
    /// text (9.4.2.2). `None` where the beacon sends no name: a hidden
    /// network's, or a mesh station's, which never does.
    pub ssid: Option<Vec<u8>>,
    /// Time units of 1024 us between two beacons (9.4.1.3).
    pub interval_tu: u16,
}

/// Frame Control's first octet in a beacon: protocol version 0, type 00,
/// subtype 1000 (9.2.4.1, Table 9-1).
const BEACON: u8 = 0b1000_0000;

/// +HTC, bit 15 of Frame Control: four octets of HT Control end the header
/// (Figure 9-128).
const HTC: u8 = 0x80;

/// The longest SSID (Figure 9-209).
const SSID_MAX: usize = 32;

/// The beacon in `mpdu`, a frame whose FCS passed and was taken off. `None`
/// for any other frame, and for a body that breaks its own lengths.
pub fn parse(mpdu: &[u8]) -> Option<Beacon> {
    // Frame Control 2, Duration 2, three addresses, Sequence Control 2.
    let (header, rest) = mpdu.split_first_chunk::<24>()?;
    if header[0] != BEACON {
        return None;
    }
    let bssid = *header[16..].first_chunk::<6>()?;
    let body = if header[1] & HTC != 0 {
        rest.get(4..)?
    } else {
        rest
    };
    // Timestamp 8, Beacon Interval 2, Capability Information 2, and then
    // the elements (Table 9-62).
    let (fixed, mut elements) = body.split_first_chunk::<12>()?;
    let interval_tu = u16::from_le_bytes([fixed[8], fixed[9]]);
    let mut ssid = None;
    while let Some((&[id, len], after)) = elements.split_first_chunk::<2>() {
        let (contents, next) = after.split_at_checked(len as usize)?;
        if id == 0 && ssid.is_none() {
            ssid = Some(contents);
        }
        elements = next;
    }
    let ssid = ssid.filter(|s| elements.is_empty() && s.len() <= SSID_MAX)?;
    // No name is an SSID of no octets, or as many NULs as the name is long:
    // the second is what access points do, not something the standard says.
    let unnamed = ssid.iter().all(|&o| o == 0);
    Some(Beacon {
        bssid,
        ssid: (!unnamed).then(|| ssid.to_vec()),
        interval_tu,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsss::header::{Preamble, Rate};
    use crate::dsss::payload;
    use crate::dsss::receive::{examine, needs, SyncDetector, Verdict};
    use crate::dsss::transmit::{beacon, frame_of, with_fcs};
    use monas_dsp::testkit::Rng;
    use num_complex::Complex;

    const AP: [u8; 6] = [2, 0, 0, 0, 0, 1];

    /// Where a beacon's elements begin: 24 octets of header, then the
    /// timestamp, the interval and the capabilities.
    const ELEMENTS: usize = 24 + 8 + 2 + 2;

    #[test]
    fn a_beacon_is_read_from_the_air() {
        let f = frame_of(
            Preamble::Long,
            Rate::M1,
            &with_fcs(&beacon(AP, b"Workbench", 100)),
            4,
        );
        let power = f.iter().map(|z| z.norm_sqr()).sum::<f64>() / f.len() as f64;
        let mut x = Rng::new(20).noise(f.len() + 6_000, 0.1);
        for (o, z) in x[700..].iter_mut().zip(&f) {
            let z = z / power.sqrt();
            *o += Complex::new(z.re as f32, z.im as f32);
        }
        let found = SyncDetector::new().push(0, &x)[0];
        let Some(Verdict::Frame(r)) = examine(&x, 0, &found) else {
            panic!("no header");
        };
        let mpdu = payload::read(&x, 0, &r).expect("held").expect("FCS");
        assert_eq!(
            parse(&mpdu),
            Some(Beacon {
                bssid: AP,
                ssid: Some(b"Workbench".to_vec()),
                interval_tu: 100,
            })
        );
    }

    #[test]
    fn a_hidden_network_has_no_name() {
        for ssid in [&b""[..], b"\0\0\0\0"] {
            let b = parse(&beacon(AP, ssid, 100)).expect("a beacon");
            assert_eq!((b.bssid, b.ssid), (AP, None));
        }
    }

    #[test]
    fn a_name_that_is_not_text_is_kept_as_sent() {
        let ssid = [0xff, 0x00, 0x41];
        let b = parse(&beacon(AP, &ssid, 100)).expect("a beacon");
        assert_eq!(b.ssid, Some(ssid.to_vec()));
    }

    #[test]
    fn a_body_that_breaks_its_lengths_is_no_beacon() {
        assert!(parse(&beacon(AP, &[b'a'; 32], 100)).is_some());
        assert_eq!(parse(&beacon(AP, &[b'a'; 33], 100)), None);
        let good = beacon(AP, b"Workbench", 100);
        assert!(parse(&good).is_some());
        // The SSID says it is longer than what is left.
        let mut long = good[..ELEMENTS + 2 + 9].to_vec();
        long[ELEMENTS + 1] = 10;
        assert_eq!(parse(&long), None);
        // An element after it does.
        let mut later = good.clone();
        later.extend([221, 200, 1, 2, 3]);
        assert_eq!(parse(&later), None);
        // One octet too many to be an element, too few to be two.
        let mut stray = good.clone();
        stray.push(0);
        assert_eq!(parse(&stray), None);
        // No SSID at all.
        assert_eq!(parse(&good[..ELEMENTS]), None);
        for n in 0..good.len() {
            let _ = parse(&good[..n]);
        }
    }

    /// Table 9-62 has one SSID, in front; one more further on names nothing.
    #[test]
    fn a_second_ssid_does_not_rename_the_network() {
        let mut two = beacon(AP, b"Workbench", 100);
        two.extend(b"\0\x05Other");
        let b = parse(&two).expect("a beacon");
        assert_eq!(b.ssid, Some(b"Workbench".to_vec()));
    }

    #[test]
    fn only_a_beacon_is_one() {
        let good = beacon(AP, b"Workbench", 100);
        assert!(parse(&good).is_some());
        // A probe response, a data frame, another protocol version.
        for first in [0x50, 0x88, 0x81] {
            let mut other = good.clone();
            other[0] = first;
            assert_eq!(parse(&other), None, "{first:#04x}");
        }
    }

    #[test]
    fn ht_control_moves_the_body() {
        let good = beacon(AP, b"Workbench", 100);
        let mut with = good[..24].to_vec();
        with[1] |= 0x80;
        with.extend([0; 4]);
        with.extend(&good[24..]);
        assert!(parse(&good).is_some());
        assert_eq!(parse(&with), parse(&good));
    }

    /// **The networks a recording's 802.11b beacons name, by hand**
    /// (`SDRTOP_REPLAY=path`, ci8 at 20 Msps on a channel centre): frames
    /// whose DATA is read, how many pass their FCS, the beacons by network,
    /// and what reading one costs. `cargo test --release
    /// a_recordings_beacons -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_recordings_beacons() {
        use std::io::Read as _;
        let Ok(path) = std::env::var("SDRTOP_REPLAY") else {
            return;
        };
        // Read a block at a time and kept only as long as a frame can last:
        // a minute at 20 Msps is 2.4 GB.
        const BLOCK: usize = 131_072;
        let mut file = std::fs::File::open(&path).unwrap();
        let mut bytes = vec![0u8; 2 * BLOCK];
        let (mut held, mut first) = (Vec::<Complex<f32>>::new(), 0u64);
        let mut detector = SyncDetector::new();
        let (mut syncs, mut frames) = (Vec::new(), Vec::new());
        let (mut found, mut good, mut bad, mut until) = (0, 0, 0, 0);
        let mut cost = std::time::Duration::ZERO;
        let mut networks = std::collections::BTreeMap::new();
        while file.read_exact(&mut bytes).is_ok() {
            let mut block: Vec<Complex<f32>> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| Complex::new(p[0] as i8 as f32 / 128.0, p[1] as i8 as f32 / 128.0))
                .collect();
            // The radio's DC off, as the worker's feed takes it: turned by a
            // whole megahertz the chips' template is no longer blind to it,
            // and frames of this channel read as another's.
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
                // A fade lets a frame's own chips be found again: a SYNC
                // inside a frame already read is that frame.
                if f.first < until {
                    return false;
                }
                if let Some(Verdict::Frame(r)) = examine(&held, first, f) {
                    if let (Ok(h), 0) = (r.header, r.shift_mhz) {
                        until = r.start + 20 * h.airtime_us(r.preamble) as u64;
                    }
                    frames.extend(payload::needs(&r).map(|n| (n, r)));
                }
                false
            });
            frames.retain(|((from, len), r)| {
                if from + *len as u64 > end {
                    return true;
                }
                let start = std::time::Instant::now();
                let read = payload::read(&held, first, r);
                cost += start.elapsed();
                match read {
                    Some(Ok(mpdu)) => {
                        good += 1;
                        if let Some(b) = parse(&mpdu) {
                            let name = b
                                .ssid
                                .map(|s| String::from_utf8_lossy(&s).escape_debug().to_string());
                            *networks.entry((b.bssid, name, b.interval_tu)).or_insert(0) += 1;
                        }
                    }
                    Some(Err(_)) => bad += 1,
                    None => panic!("the stretch was let go too early"),
                }
                false
            });
            // What a waiting frame still needs, and a header's length more.
            let keep = frames
                .iter()
                .map(|((from, _), _)| *from)
                .min()
                .unwrap_or(end)
                .min(end.saturating_sub(8_000));
            held.drain(..keep.saturating_sub(first) as usize);
            first = first.max(keep);
        }
        let read = (good + bad).max(1) as f64;
        eprintln!(
            "{found} SYNCs; DATA read {}: FCS good {good}, failed {bad}; {:.2} ms a frame",
            good + bad,
            cost.as_secs_f64() * 1e3 / read
        );
        for ((_, name, interval), n) in &networks {
            eprintln!("  {n:4} beacons, every {interval} TU: {name:?}");
        }
    }
}
