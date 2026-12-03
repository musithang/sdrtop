// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The bands a listener starts from, each with its mode, its width and its
//! channel grid.
//!
//! **Every grid is read from its source, cited beside it.** A channel here
//! is a frequency some document assigns, under the name that document gives
//! it; where the document gives no name and the names in use are a habit
//! (CB's numbers, PMR446's), that is said beside the grid. A band whose
//! source could not be read is not here.
//!
//! The width and the starting channel are a receiver's choices, not the
//! band's law, and are said as such: the start is a calling or emergency
//! channel where the source names one, the band's first channel otherwise.

use std::sync::OnceLock;

use super::settings::Demodulation;

/// A frequency on a band's grid, and its name there when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub hz: u64,
    /// The designator its source gives it: "16", "V40", "118.035". None on
    /// a grid of frequencies only, such as broadcast FM's.
    pub name: Option<String>,
}

/// A band to listen in.
#[derive(Debug)]
pub struct Band {
    /// What a preset names it by.
    pub id: &'static str,
    /// What it is called on the screen.
    pub title: &'static str,
    pub mode: Demodulation,
    /// The channel width the band starts at, edge to edge, Hz.
    pub bandwidth_hz: f64,
    /// The raster the dial's scale is drawn on, Hz.
    pub step_hz: u64,
    /// The channel the band opens on.
    pub start_hz: u64,
    /// Whether the channel names are short enough to print along the dial.
    pub names_on_dial: bool,
    /// Where the grid comes from, as a reader would look it up.
    pub source: &'static str,
    grid: fn() -> Vec<Channel>,
}

/// Every band, in the menu's order.
pub const BANDS: &[Band] = &[
    Band {
        id: "fm_broadcast",
        title: "FM broadcast",
        mode: Demodulation::Wfm,
        bandwidth_hz: 200_000.0,
        step_hz: 100_000,
        start_hz: 87_600_000,
        names_on_dial: false,
        source: "GE84, the Regional Agreement for FM sound broadcasting in 87.5-108 MHz (Geneva, 1984): its plan's 100 kHz channel spacing",
        grid: fm_broadcast,
    },
    Band {
        id: "aviation",
        title: "Aviation",
        mode: Demodulation::Am,
        bandwidth_hz: 5_000.0,
        step_hz: 25_000,
        start_hz: 121_500_000,
        names_on_dial: false,
        source: "ICAO Annex 10, Volume V, 3rd edition: 4.1.2, 4.1.3, 4.1.6.1.1 (Lists A and B) and Table 4-1 (bis)",
        grid: aviation,
    },
    Band {
        id: "marine",
        title: "Marine",
        mode: Demodulation::Nfm,
        bandwidth_hz: 16_000.0,
        step_hz: 25_000,
        start_hz: 156_800_000,
        names_on_dial: true,
        source: "ITU Radio Regulations, Appendix 18, as reproduced in Table 1 of Report ITU-R M.2231-1 (2014)",
        grid: marine,
    },
    Band {
        id: "pmr446",
        title: "PMR446",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 12_500,
        start_hz: 446_006_250,
        names_on_dial: true,
        source: "ECC/DEC/(15)05, amended 2 March 2018, decides 2: 446.0-446.2 MHz, 12.5 kHz spacing, lowest carrier 446.00625 MHz",
        grid: pmr446,
    },
    Band {
        id: "lpd433",
        title: "LPD433",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 25_000,
        start_hz: 433_075_000,
        names_on_dial: true,
        source: "ERC/REC 70-03 Annex 1 for the band 433.050-434.790 MHz; the 69 channels are the handhelds' own, as Wikipedia's LPD433 lists them",
        grid: lpd433,
    },
    Band {
        id: "cb",
        title: "CB",
        mode: Demodulation::Nfm,
        bandwidth_hz: 10_000.0,
        step_hz: 10_000,
        start_hz: 26_965_000,
        names_on_dial: true,
        source: "ECC/DEC/(11)03, amended 17 June 2016, decides 2: 26.960-27.410 MHz at 10 kHz, without 26.995, 27.045, 27.095, 27.145 and 27.195 MHz",
        grid: cb,
    },
    Band {
        id: "ham_2m",
        title: "2 m",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 12_500,
        start_hz: 145_500_000,
        names_on_dial: true,
        source: "IARU Region 1 VHF Handbook 10.03 (February 2026): the 144 MHz band plan, and the channel designation system for VHF/UHF FM channels",
        grid: ham_2m,
    },
    Band {
        id: "ham_70cm",
        title: "70 cm",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 12_500,
        start_hz: 433_500_000,
        names_on_dial: true,
        source: "IARU Region 1 VHF Handbook 10.03 (February 2026): the 432 MHz band plan, and the channel designation system for VHF/UHF FM channels",
        grid: ham_70cm,
    },
];

/// The band named `id`.
pub fn band(id: &str) -> Option<&'static Band> {
    BANDS.iter().find(|b| b.id == id)
}

/// The grids, built once each on first use.
static GRIDS: [OnceLock<Vec<Channel>>; BANDS.len()] = [const { OnceLock::new() }; BANDS.len()];

/// Two frequencies within this are the same channel: 8.33 kHz channels fall
/// between whole hertz.
const SAME_HZ: u64 = 2;

impl Band {
    /// Its channels, lowest first.
    pub fn channels(&self) -> &'static [Channel] {
        let i = BANDS
            .iter()
            .position(|b| b.id == self.id)
            .expect("a band is one of BANDS");
        GRIDS[i].get_or_init(BANDS[i].grid)
    }

    /// Where the band begins and ends, Hz: half a step under its lowest
    /// channel and half a step over its highest.
    pub fn edges(&self) -> Option<(f64, f64)> {
        let c = self.channels();
        let half = self.step_hz as f64 / 2.0;
        Some((c.first()?.hz as f64 - half, c.last()?.hz as f64 + half))
    }

    /// Whether `hz` is on the band, between its [`edges`](Self::edges).
    pub fn contains(&self, hz: f64) -> bool {
        self.edges().is_some_and(|(lo, hi)| (lo..=hi).contains(&hz))
    }

    /// The channel nearest `hz`, when `hz` is on the band.
    pub fn nearest(&self, hz: f64) -> Option<&'static Channel> {
        if !self.contains(hz) {
            return None;
        }
        self.channels().iter().min_by(|a, b| {
            (a.hz as f64 - hz)
                .abs()
                .total_cmp(&(b.hz as f64 - hz).abs())
        })
    }

    /// The channel at `hz`, give or take the hertz an 8.33 kHz channel
    /// rounds to.
    pub fn at(&self, hz: u64) -> Option<&'static Channel> {
        self.channels()
            .iter()
            .find(|c| c.hz.abs_diff(hz) <= SAME_HZ)
    }

    /// The next channel above `hz`, or below it; None past the band's end.
    pub fn next(&self, hz: u64, up: bool) -> Option<&'static Channel> {
        let c = self.channels();
        if up {
            c.iter().find(|c| c.hz > hz + SAME_HZ)
        } else {
            c.iter().rev().find(|c| c.hz + SAME_HZ < hz)
        }
    }
}

/// `n` channels from `first_hz`, `step_hz` apart, each named by `name`.
fn raster(
    first_hz: u64,
    step_hz: u64,
    n: u64,
    name: impl Fn(u64) -> Option<String>,
) -> Vec<Channel> {
    (0..n)
        .map(|i| Channel {
            hz: first_hz + i * step_hz,
            name: name(i),
        })
        .collect()
}

/// GE84 plans 87.5-108 MHz with 100 kHz between channels: every 100 kHz
/// inside the band, 87.6 to 107.9 MHz. Stations name themselves, by RDS.
fn fm_broadcast() -> Vec<Channel> {
    raster(87_600_000, 100_000, 204, |_| None)
}

/// The aeronautical mobile (R) service's VHF voice channels.
///
/// Annex 10 Volume V, 4.1.6.1.1: List A, the 25 kHz assignments,
/// 118.000-121.450, 121.550-123.050 and 123.150-136.975 MHz; List B, the
/// 8.33 kHz ones, the same but ending at 136.475 MHz (Note 1 to 4.1.6.1:
/// 136.500-136.975 MHz takes no channel narrower than 25 kHz). 121.500 MHz
/// is the emergency channel (4.1.3.1.1) and 123.100 MHz the auxiliary
/// search and rescue one (4.1.3.4.1), the two the lists step around.
///
/// The names are Table 4-1 (bis)'s: in each 25 kHz block the 8.33 kHz
/// channels are named 5, 10 and 15 kHz above the block's own frequency
/// (118.0000 is "118.005", 118.0083 "118.010", 118.0167 "118.015"). Where a
/// 25 kHz channel and an 8.33 kHz one share a frequency, both names.
fn aviation() -> Vec<Channel> {
    let a = |khz: u64| {
        (118_000..=121_450).contains(&khz)
            || (121_550..=123_050).contains(&khz)
            || (123_150..=136_975).contains(&khz)
    };
    let b = |khz: u64| {
        (118_000..=121_450).contains(&khz)
            || (121_550..=123_050).contains(&khz)
            || (123_150..=136_475).contains(&khz)
    };
    let mhz = |khz: u64| format!("{}.{:03}", khz / 1000, khz % 1000);
    let mut out = Vec::new();
    for block in (118_000..=136_975).step_by(25) {
        match (a(block), b(block)) {
            (true, true) => out.push(Channel {
                hz: block * 1000,
                name: Some(format!("{} / {}", mhz(block), mhz(block + 5))),
            }),
            (true, false) => out.push(Channel {
                hz: block * 1000,
                name: Some(mhz(block)),
            }),
            _ => {}
        }
        if block == 121_500 || block == 123_100 {
            out.push(Channel {
                hz: block * 1000,
                name: Some(mhz(block)),
            });
        }
        // The block's other two 8.33 kHz channels, a third and two thirds
        // of 25 kHz above it, each on List B only if it is not past the
        // list's end.
        for k in 1..=2u64 {
            let hz = block * 1000 + (25_000 * k + 1) / 3;
            if b(block) && b(hz / 1000) {
                out.push(Channel {
                    hz,
                    name: Some(mhz(block + 5 * (k + 1))),
                });
            }
        }
    }
    out
}

/// Appendix 18's channels: (designator, from ship stations, from coast
/// stations), kHz, in the table's order. A coast frequency equal to the
/// ship's is a single-frequency channel; 0 is none (the table's blank).
///
/// The table's frequencies have not moved since; what WRC-15 and WRC-19
/// changed is how some channels are used (VDES on 24-26 and 84-86, the
/// four-digit designators for a duplex channel's halves used simplex),
/// which are these same frequencies under other names.
const APPENDIX_18: &[(&str, u64, u64)] = &[
    ("60", 156_025, 160_625),
    ("01", 156_050, 160_650),
    ("61", 156_075, 160_675),
    ("02", 156_100, 160_700),
    ("62", 156_125, 160_725),
    ("03", 156_150, 160_750),
    ("63", 156_175, 160_775),
    ("04", 156_200, 160_800),
    ("64", 156_225, 160_825),
    ("05", 156_250, 160_850),
    ("65", 156_275, 160_875),
    ("06", 156_300, 0),
    ("66", 156_325, 160_925),
    ("07", 156_350, 160_950),
    ("67", 156_375, 156_375),
    ("08", 156_400, 0),
    ("68", 156_425, 156_425),
    ("09", 156_450, 156_450),
    ("69", 156_475, 156_475),
    ("10", 156_500, 156_500),
    ("70", 156_525, 156_525),
    ("11", 156_550, 156_550),
    ("71", 156_575, 156_575),
    ("12", 156_600, 156_600),
    ("72", 156_625, 0),
    ("13", 156_650, 156_650),
    ("73", 156_675, 156_675),
    ("14", 156_700, 156_700),
    ("74", 156_725, 156_725),
    ("15", 156_750, 156_750),
    ("75", 156_775, 156_775),
    ("16", 156_800, 156_800),
    ("76", 156_825, 156_825),
    ("17", 156_850, 156_850),
    ("77", 156_875, 0),
    ("18", 156_900, 161_500),
    ("78", 156_925, 161_525),
    ("19", 156_950, 161_550),
    ("79", 156_975, 161_575),
    ("20", 157_000, 161_600),
    ("80", 157_025, 161_625),
    ("21", 157_050, 161_650),
    ("81", 157_075, 161_675),
    ("22", 157_100, 161_700),
    ("82", 157_125, 161_725),
    ("23", 157_150, 161_750),
    ("83", 157_175, 161_775),
    ("24", 157_200, 161_800),
    ("84", 157_225, 161_825),
    ("25", 157_250, 161_850),
    ("85", 157_275, 161_875),
    ("26", 157_300, 161_900),
    ("86", 157_325, 161_925),
    ("27", 157_350, 161_950),
    ("87", 157_375, 157_375),
    ("28", 157_400, 162_000),
    ("88", 157_425, 157_425),
    ("AIS 1", 161_975, 161_975),
    ("AIS 2", 162_025, 162_025),
];

/// Every frequency of Appendix 18 once, by frequency: a duplex channel's
/// coast side named "NN coast".
fn marine() -> Vec<Channel> {
    let mut out: Vec<Channel> = Vec::new();
    for &(name, ship, coast) in APPENDIX_18 {
        out.push(Channel {
            hz: ship * 1000,
            name: Some(name.to_string()),
        });
        if coast != 0 && coast != ship {
            out.push(Channel {
                hz: coast * 1000,
                name: Some(format!("{name} coast")),
            });
        }
    }
    out.sort_by_key(|c| c.hz);
    out
}

/// Sixteen 12.5 kHz channels from 446.00625 MHz fill 446.0-446.2 MHz. The
/// decision gives them no numbers; 1 to 16 upward is what the handhelds
/// print.
fn pmr446() -> Vec<Channel> {
    raster(446_006_250, 12_500, 16, |i| Some((i + 1).to_string()))
}

/// 69 channels 25 kHz apart from 433.075 to 434.775 MHz, inside the band
/// ERC/REC 70-03 opens to short range devices. The recommendation sets no
/// channels: this raster and its numbers are the handhelds'.
fn lpd433() -> Vec<Channel> {
    raster(433_075_000, 25_000, 69, |i| Some((i + 1).to_string()))
}

/// 26.960-27.410 MHz at 10 kHz is 45 channels centred 26.965 to 27.405 MHz;
/// the decision takes five out. It numbers none: the forty left, 1 to 40
/// upward, are the numbers every CB set uses.
fn cb() -> Vec<Channel> {
    const OUT: [u64; 5] = [26_995_000, 27_045_000, 27_095_000, 27_145_000, 27_195_000];
    (0..45u64)
        .map(|i| 26_965_000 + i * 10_000)
        .filter(|hz| !OUT.contains(hz))
        .enumerate()
        .map(|(n, hz)| Channel {
            hz,
            name: Some((n + 1).to_string()),
        })
        .collect()
}

/// The 145 MHz FM channels: V00 is 145.000 MHz, one up each 12.5 kHz, and
/// "FM channels only exist for the segment with the channel frequencies
/// 145.000 -- 145.800 MHz". A repeater output takes an R: the band plan's
/// "Repeater Output exclusive" segment, 145.575 to 145.7875 MHz.
fn ham_2m() -> Vec<Channel> {
    raster(145_000_000, 12_500, 65, |i| {
        let r = if (46..=63).contains(&i) { "R" } else { "" };
        Some(format!("{r}V{i:02}"))
    })
}

/// The 435 MHz FM channels the band plan sets: U000 is 430 MHz, one up each
/// 12.5 kHz. Repeater inputs 433.000-433.3875 MHz; the simplex channels,
/// 25 kHz apart, 433.400-433.575 MHz with 433.500 the calling one; repeater
/// outputs 434.600-434.9875 MHz and 438.650-439.5875 MHz, with an R.
fn ham_70cm() -> Vec<Channel> {
    let u = |n: u64, r: bool| Channel {
        hz: 430_000_000 + n * 12_500,
        name: Some(format!("{}U{n:03}", if r { "R" } else { "" })),
    };
    let mut out = Vec::new();
    out.extend((240..=271).map(|n| u(n, false)));
    out.extend((272..=286).step_by(2).map(|n| u(n, false)));
    out.extend((368..=399).map(|n| u(n, true)));
    out.extend((692..=767).map(|n| u(n, true)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(b: &Band, hz: u64) -> Option<&str> {
        b.at(hz).and_then(|c| c.name.as_deref())
    }

    #[test]
    fn every_band_opens_on_its_own_grid_at_a_width_its_mode_takes() {
        for b in BANDS {
            assert!(b.at(b.start_hz).is_some(), "{} starts off its grid", b.id);
            let (lo, hi) = b.edges().expect("a band has channels");
            assert!(
                lo < b.start_hz as f64 && (b.start_hz as f64) < hi,
                "{}",
                b.id
            );
            let (lo, hi) = monas_demod::listen::ListenMode::from(b.mode).bandwidth_range_hz();
            assert!((lo..=hi).contains(&b.bandwidth_hz), "{}", b.id);
            let c = b.channels();
            assert!(
                c.windows(2).all(|w| w[0].hz < w[1].hz),
                "{} is not sorted",
                b.id
            );
        }
    }

    #[test]
    fn an_833_channel_is_named_as_the_annex_pairs_it() {
        let air = band("aviation").unwrap();
        assert_eq!(named(air, 118_033_333), Some("118.035"));
        assert_eq!(named(air, 118_008_333), Some("118.010"));
        assert_eq!(named(air, 118_000_000), Some("118.000 / 118.005"));
        assert_eq!(named(air, 118_025_000), Some("118.025 / 118.030"));
        // 25 kHz only above 136.475 MHz.
        assert_eq!(named(air, 136_500_000), Some("136.500"));
        assert!(air.at(136_483_333).is_none());
        // The emergency channel, and the guard around it.
        assert_eq!(named(air, 121_500_000), Some("121.500"));
        assert!(air.at(121_475_000).is_none() && air.at(121_458_333).is_none());
        assert_eq!(named(air, 123_100_000), Some("123.100"));
    }

    #[test]
    fn sixteen_calls_and_a_duplex_channel_has_its_coast_side() {
        let sea = band("marine").unwrap();
        assert_eq!(named(sea, 156_800_000), Some("16"));
        assert_eq!(named(sea, 157_300_000), Some("26"));
        assert_eq!(named(sea, 161_900_000), Some("26 coast"));
        assert_eq!(named(sea, 161_975_000), Some("AIS 1"));
        // 59 designators, 33 of them with a coast side of their own.
        assert_eq!(sea.channels().len(), 59 + 33);
    }

    #[test]
    fn cb_has_forty_channels_and_none_of_the_five_taken_out() {
        let cb = band("cb").unwrap();
        assert_eq!(cb.channels().len(), 40);
        assert_eq!(named(cb, 27_005_000), Some("4"));
        assert_eq!(named(cb, 27_055_000), Some("8"));
        assert_eq!(named(cb, 27_405_000), Some("40"));
        assert!(cb.at(26_995_000).is_none());
    }

    #[test]
    fn pmr446_and_lpd433_fill_their_bands() {
        let pmr = band("pmr446").unwrap();
        assert_eq!(pmr.channels().len(), 16);
        assert_eq!(named(pmr, 446_193_750), Some("16"));
        let lpd = band("lpd433").unwrap();
        assert_eq!(named(lpd, 434_775_000), Some("69"));
    }

    #[test]
    fn the_ham_channels_follow_the_designation_system() {
        let two = band("ham_2m").unwrap();
        assert_eq!(named(two, 145_500_000), Some("V40"));
        assert_eq!(named(two, 145_600_000), Some("RV48"));
        let seventy = band("ham_70cm").unwrap();
        assert_eq!(named(seventy, 433_500_000), Some("U280"));
        assert_eq!(named(seventy, 434_600_000), Some("RU368"));
        assert_eq!(named(seventy, 438_650_000), Some("RU692"));
        // Simplex is 25 kHz apart: no channel between two.
        assert!(seventy.at(433_512_500).is_none());
    }

    #[test]
    fn a_frequency_snaps_to_its_nearest_channel_and_steps_to_the_next() {
        let cb = band("cb").unwrap();
        assert_eq!(cb.nearest(26_993_000.0).map(|c| c.hz), Some(26_985_000));
        assert_eq!(cb.next(26_985_000, true).map(|c| c.hz), Some(27_005_000));
        assert_eq!(cb.next(26_965_000, false), None);
        assert!(cb.nearest(28_000_000.0).is_none());
        let air = band("aviation").unwrap();
        assert_eq!(air.next(118_000_000, true).map(|c| c.hz), Some(118_008_333));
    }
}
