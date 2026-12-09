// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Where amateurs talk on each band, by the IARU band plan of the listener's
//! Region: the part of the band where single sideband voice is at home, and
//! the frequencies the plan names inside or beside it (the beacons, the DX
//! windows, slow-scan television, low power, emergencies, calling).
//!
//! A band plan is a recommendation the amateurs of a Region make to
//! themselves, not a law, and a country's own plan may differ; what is shown
//! from here is said to be the plan's, never what is heard.
//!
//! **Typed from the documents, each named with its edition**, because these
//! are short tables a person reads once, not data that changes by the
//! season:
//!
//! - Region 1: the IARU Region 1 HF band plan, as revised at the Interim
//!   Meeting Vienna 2016, effective 1 June 2016; the VHF band plan and the
//!   UHF band plan, effective December 2020 (VGC Novi Sad).
//! - Region 2: the IARU Region 2 Band Plan, September 2020.
//! - Region 3: the IARU Region 3 Band Plan, Document R3-004 Rev. 2, agreed by
//!   the 19th Region 3 Conference, 6 November 2024.
//!
//! The voice segment is the plan's "all modes" stretch at 2700 Hz where SSB
//! is meant, leaving out the stretches the plan gives to digimodes and to
//! unattended data stations. Region 3 names no SSB stretch on 2 m or 70 cm;
//! there the plan's DX calling frequency and its weak signal segment stand in,
//! and the words say so.

use super::itu::Region;

/// What a frequency the plan names is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// The International Beacon Project's frequency.
    Beacons,
    /// A window or centre of activity for long-distance contacts.
    Dxpedition,
    /// Image modes: slow-scan television and fax.
    Sstv,
    /// Low power.
    Qrp,
    /// Emergency traffic.
    Emergency,
    /// Where an SSB call is made on VHF and UHF.
    Calling,
}

/// A frequency the plan names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub hz: u64,
    pub name: &'static str,
    pub kind: MarkKind,
}

/// The stretch of a band where voice is at home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub lo_hz: u64,
    pub hi_hz: u64,
    /// What the plan calls it.
    pub words: &'static str,
}

/// One band's plan in one Region: the band's own edges, the voice segment,
/// the marks.
struct Plan {
    band_lo_hz: u64,
    band_hi_hz: u64,
    phone: Segment,
    marks: &'static [Mark],
}

const fn k(khz: u64) -> u64 {
    khz * 1000
}

const fn m(name: &'static str, khz: u64, kind: MarkKind) -> Mark {
    Mark {
        hz: khz * 1000,
        name,
        kind,
    }
}

const fn seg(lo_khz: u64, hi_khz: u64, words: &'static str) -> Segment {
    Segment {
        lo_hz: lo_khz * 1000,
        hi_hz: hi_khz * 1000,
        words,
    }
}

use MarkKind::*;

const ALL: &str = "all modes, phone";
const SIXTY: &str = "all modes, USB for voice";

/// The ids of the SSB bands, lowest first, and each Region's plan for them.
const TABLE: &[(&str, [Plan; 3])] = &[
    (
        "ssb_160",
        [
            Plan {
                band_lo_hz: k(1810),
                band_hi_hz: k(2000),
                phone: seg(1843, 2000, ALL),
                marks: &[],
            },
            Plan {
                band_lo_hz: k(1800),
                band_hi_hz: k(2000),
                phone: seg(1840, 2000, ALL),
                marks: &[m("QRP", 1910, Qrp)],
            },
            Plan {
                band_lo_hz: k(1800),
                band_hi_hz: k(2000),
                phone: seg(1840, 2000, ALL),
                marks: &[],
            },
        ],
    ),
    (
        "ssb_80",
        [
            Plan {
                band_lo_hz: k(3500),
                band_hi_hz: k(3800),
                phone: seg(3600, 3800, ALL),
                marks: &[
                    m("QRP", 3690, Qrp),
                    m("SSTV", 3735, Sstv),
                    m("emergency", 3760, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(3500),
                band_hi_hz: k(4000),
                phone: seg(3600, 4000, ALL),
                marks: &[
                    m("QRP", 3690, Qrp),
                    m("SSTV", 3735, Sstv),
                    m("emergency", 3750, Emergency),
                    m("SSTV", 3845, Sstv),
                    m("emergency", 3985, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(3500),
                band_hi_hz: k(3900),
                phone: seg(3535, 3900, ALL),
                marks: &[
                    m("emergency", 3600, Emergency),
                    m("QRP", 3690, Qrp),
                    m("SSTV", 3735, Sstv),
                    m("DX", 3795, Dxpedition),
                    m("SSTV", 3845, Sstv),
                ],
            },
        ],
    ),
    (
        "ssb_60",
        [
            Plan {
                band_lo_hz: 5_351_500,
                band_hi_hz: 5_366_500,
                phone: seg(5354, 5366, SIXTY),
                marks: &[],
            },
            Plan {
                band_lo_hz: 5_351_500,
                band_hi_hz: 5_366_500,
                phone: seg(5354, 5366, SIXTY),
                marks: &[],
            },
            Plan {
                band_lo_hz: 5_351_500,
                band_hi_hz: 5_366_500,
                phone: seg(5354, 5366, SIXTY),
                marks: &[],
            },
        ],
    ),
    (
        "ssb_40",
        [
            Plan {
                band_lo_hz: k(7000),
                band_hi_hz: k(7200),
                phone: seg(7060, 7200, ALL),
                marks: &[
                    m("QRP", 7090, Qrp),
                    m("emergency", 7110, Emergency),
                    m("SSTV", 7165, Sstv),
                ],
            },
            Plan {
                band_lo_hz: k(7000),
                band_hi_hz: k(7300),
                phone: seg(7053, 7300, ALL),
                marks: &[
                    m("emergency", 7060, Emergency),
                    m("QRP", 7090, Qrp),
                    m("SSTV", 7165, Sstv),
                    m("emergency", 7240, Emergency),
                    m("emergency", 7275, Emergency),
                    m("QRP", 7285, Qrp),
                ],
            },
            Plan {
                band_lo_hz: k(7000),
                band_hi_hz: k(7200),
                phone: seg(7040, 7200, ALL),
                marks: &[
                    m("QRP", 7090, Qrp),
                    m("DX", 7095, Dxpedition),
                    m("emergency", 7110, Emergency),
                    m("SSTV", 7165, Sstv),
                ],
            },
        ],
    ),
    (
        "ssb_20",
        [
            Plan {
                band_lo_hz: k(14000),
                band_hi_hz: k(14350),
                phone: seg(14125, 14350, ALL),
                marks: &[
                    m("beacons", 14100, Beacons),
                    m("DXped", 14195, Dxpedition),
                    m("SSTV", 14230, Sstv),
                    m("QRP", 14285, Qrp),
                    m("emergency", 14300, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(14000),
                band_hi_hz: k(14350),
                phone: seg(14112, 14350, ALL),
                marks: &[
                    m("beacons", 14100, Beacons),
                    m("SSTV", 14230, Sstv),
                    m("QRP", 14285, Qrp),
                    m("emergency", 14300, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(14000),
                band_hi_hz: k(14350),
                phone: seg(14112, 14350, ALL),
                marks: &[
                    m("beacons", 14100, Beacons),
                    m("DX", 14195, Dxpedition),
                    m("SSTV", 14230, Sstv),
                    m("QRP", 14285, Qrp),
                    m("emergency", 14300, Emergency),
                ],
            },
        ],
    ),
    (
        "ssb_17",
        [
            Plan {
                band_lo_hz: k(18068),
                band_hi_hz: k(18168),
                phone: seg(18120, 18168, ALL),
                marks: &[
                    m("beacons", 18110, Beacons),
                    m("QRP", 18130, Qrp),
                    m("emergency", 18160, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(18068),
                band_hi_hz: k(18168),
                phone: seg(18120, 18168, ALL),
                marks: &[
                    m("beacons", 18110, Beacons),
                    m("QRP", 18130, Qrp),
                    m("emergency", 18160, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(18068),
                band_hi_hz: k(18168),
                phone: seg(18120, 18168, ALL),
                marks: &[
                    m("beacons", 18110, Beacons),
                    m("QRP", 18130, Qrp),
                    m("emergency", 18160, Emergency),
                ],
            },
        ],
    ),
    (
        "ssb_15",
        [
            Plan {
                band_lo_hz: k(21000),
                band_hi_hz: k(21450),
                phone: seg(21151, 21450, ALL),
                marks: &[
                    m("beacons", 21150, Beacons),
                    m("QRP", 21285, Qrp),
                    m("SSTV", 21340, Sstv),
                    m("emergency", 21360, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(21000),
                band_hi_hz: k(21450),
                phone: seg(21151, 21450, ALL),
                marks: &[
                    m("beacons", 21150, Beacons),
                    m("QRP", 21285, Qrp),
                    m("SSTV", 21340, Sstv),
                    m("emergency", 21360, Emergency),
                ],
            },
            Plan {
                band_lo_hz: k(21000),
                band_hi_hz: k(21450),
                phone: seg(21151, 21450, ALL),
                marks: &[
                    m("beacons", 21150, Beacons),
                    m("DX", 21295, Dxpedition),
                    m("SSTV", 21340, Sstv),
                    m("emergency", 21360, Emergency),
                ],
            },
        ],
    ),
    (
        "ssb_12",
        [
            Plan {
                band_lo_hz: k(24890),
                band_hi_hz: k(24990),
                phone: seg(24940, 24990, ALL),
                marks: &[m("beacons", 24930, Beacons), m("QRP", 24950, Qrp)],
            },
            Plan {
                band_lo_hz: k(24890),
                band_hi_hz: k(24990),
                phone: seg(24940, 24990, ALL),
                marks: &[m("beacons", 24930, Beacons), m("QRP", 24950, Qrp)],
            },
            Plan {
                band_lo_hz: k(24890),
                band_hi_hz: k(24990),
                phone: seg(24940, 24990, ALL),
                marks: &[m("beacons", 24930, Beacons), m("QRP", 24950, Qrp)],
            },
        ],
    ),
    (
        "ssb_10",
        [
            Plan {
                band_lo_hz: k(28000),
                band_hi_hz: k(29700),
                phone: seg(28320, 29000, ALL),
                marks: &[
                    m("beacons", 28200, Beacons),
                    m("QRP", 28360, Qrp),
                    m("SSTV", 28680, Sstv),
                ],
            },
            Plan {
                band_lo_hz: k(28000),
                band_hi_hz: k(29700),
                phone: seg(28320, 29000, ALL),
                marks: &[
                    m("beacons", 28200, Beacons),
                    m("QRP", 28360, Qrp),
                    m("SSTV", 28680, Sstv),
                ],
            },
            Plan {
                band_lo_hz: k(28000),
                band_hi_hz: k(29700),
                phone: seg(28225, 29100, ALL),
                marks: &[
                    m("beacons", 28200, Beacons),
                    m("QRP", 28360, Qrp),
                    m("DX", 28495, Dxpedition),
                    m("SSTV", 28680, Sstv),
                ],
            },
        ],
    ),
    (
        "ssb_2",
        [
            Plan {
                band_lo_hz: k(144_000),
                band_hi_hz: k(146_000),
                phone: seg(144_150, 144_400, "SSB, telegraphy, MGM"),
                marks: &[m("SSB", 144_300, Calling)],
            },
            Plan {
                band_lo_hz: k(144_000),
                band_hi_hz: k(148_000),
                phone: seg(144_150, 144_360, "CW, SSB, weak signal"),
                marks: &[
                    m("calling", 144_200, Calling),
                    m("calling", 144_300, Calling),
                ],
            },
            Plan {
                band_lo_hz: k(144_000),
                band_hi_hz: k(148_000),
                phone: seg(144_035, 144_400, "all modes, no SSB segment named"),
                marks: &[m("DX calling", 144_100, Calling)],
            },
        ],
    ),
    (
        "ssb_70",
        [
            Plan {
                band_lo_hz: k(430_000),
                band_hi_hz: k(440_000),
                phone: seg(432_100, 432_400, "MGM, telegraphy, SSB"),
                marks: &[m("SSB", 432_200, Calling)],
            },
            Plan {
                band_lo_hz: k(420_000),
                band_hi_hz: k(450_000),
                phone: seg(432_100, 432_300, "CW, SSB, weak signal"),
                marks: &[m("calling", 432_100, Calling)],
            },
            Plan {
                band_lo_hz: k(430_000),
                band_hi_hz: k(440_000),
                phone: seg(
                    431_900,
                    432_240,
                    "EME and weak signal, no SSB segment named",
                ),
                marks: &[],
            },
        ],
    ),
];

fn plan(band_id: &str, region: Region) -> Option<&'static Plan> {
    let (_, plans) = TABLE.iter().find(|(id, _)| *id == band_id)?;
    Some(&plans[usize::from(region.number() - 1)])
}

/// The voice segment of a band in a Region; None for a band that is not one
/// of the SSB bands.
pub fn phone(band_id: &str, region: Region) -> Option<Segment> {
    plan(band_id, region).map(|p| p.phone)
}

/// The amateur band's own edges in a Region's plan, Hz: what the segment
/// and the marks lie inside.
pub fn band_edges(band_id: &str, region: Region) -> Option<(u64, u64)> {
    plan(band_id, region).map(|p| (p.band_lo_hz, p.band_hi_hz))
}

/// The voice segment with no Region known: from the lowest of the three
/// Regions' segments to the highest.
pub fn widest(band_id: &str) -> Option<Segment> {
    let (_, plans) = TABLE.iter().find(|(id, _)| *id == band_id)?;
    Some(Segment {
        lo_hz: plans.iter().map(|p| p.phone.lo_hz).min()?,
        hi_hz: plans.iter().map(|p| p.phone.hi_hz).max()?,
        words: "every Region's, set your position for yours",
    })
}

/// The frequencies a Region's plan names on a band, lowest first.
pub fn marks(band_id: &str, region: Region) -> &'static [Mark] {
    plan(band_id, region).map_or(&[], |p| p.marks)
}

/// The document a Region's plan is typed from.
pub fn edition(region: Region) -> &'static str {
    match region {
        Region::One => {
            "IARU Region 1 HF band plan, effective 1 June 2016; VHF and UHF band plans, effective December 2020"
        }
        Region::Two => "IARU Region 2 Band Plan, September 2020",
        Region::Three => "IARU Region 3 Band Plan, R3-004 Rev. 2, November 2024",
    }
}

/// The SSB bands' ids, lowest first.
pub fn band_ids() -> impl Iterator<Item = &'static str> {
    TABLE.iter().map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGIONS: [Region; 3] = [Region::One, Region::Two, Region::Three];

    #[test]
    fn region_one_segments_are_the_plans() {
        let want: [(&str, u64, u64); 11] = [
            ("ssb_160", 1_843_000, 2_000_000),
            ("ssb_80", 3_600_000, 3_800_000),
            ("ssb_60", 5_354_000, 5_366_000),
            ("ssb_40", 7_060_000, 7_200_000),
            ("ssb_20", 14_125_000, 14_350_000),
            ("ssb_17", 18_120_000, 18_168_000),
            ("ssb_15", 21_151_000, 21_450_000),
            ("ssb_12", 24_940_000, 24_990_000),
            ("ssb_10", 28_320_000, 29_000_000),
            ("ssb_2", 144_150_000, 144_400_000),
            ("ssb_70", 432_100_000, 432_400_000),
        ];
        for (id, lo, hi) in want {
            let s = phone(id, Region::One).expect(id);
            assert_eq!((s.lo_hz, s.hi_hz), (lo, hi), "{id}");
        }
    }

    #[test]
    fn every_segment_and_mark_lies_inside_its_band() {
        for (id, plans) in TABLE {
            for (p, r) in plans.iter().zip(REGIONS) {
                let (lo, hi) = band_edges(id, r).unwrap();
                assert_eq!((lo, hi), (p.band_lo_hz, p.band_hi_hz));
                let inside = |hz: u64| (lo..=hi).contains(&hz);
                assert!(p.phone.lo_hz < p.phone.hi_hz, "{id} {r:?}");
                assert!(inside(p.phone.lo_hz) && inside(p.phone.hi_hz), "{id} {r:?}");
                for mk in p.marks {
                    assert!(inside(mk.hz), "{id} {r:?} {}", mk.name);
                }
                assert!(
                    p.marks.windows(2).all(|w| w[0].hz <= w[1].hz),
                    "{id} {r:?} marks lowest first"
                );
            }
        }
    }

    #[test]
    fn twenty_metres_carries_its_marks() {
        let got: Vec<(u64, MarkKind)> = marks("ssb_20", Region::One)
            .iter()
            .map(|m| (m.hz / 1000, m.kind))
            .collect();
        assert_eq!(
            got,
            [
                (14100, Beacons),
                (14195, Dxpedition),
                (14230, Sstv),
                (14285, Qrp),
                (14300, Emergency)
            ]
        );
    }

    #[test]
    fn the_widest_holds_every_regions_segment() {
        for id in band_ids() {
            let w = widest(id).unwrap();
            for r in REGIONS {
                let s = phone(id, r).unwrap();
                assert!(w.lo_hz <= s.lo_hz && s.hi_hz <= w.hi_hz, "{id} {r:?}");
            }
        }
    }

    #[test]
    fn an_unknown_band_has_no_plan() {
        assert_eq!(phone("pmr446", Region::One), None);
        assert_eq!(widest("sw_41"), None);
        assert!(marks("cb", Region::Two).is_empty());
    }
}
