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
//! Region 3's plan names no FM calling frequency on the amateur bands; those
//! two open where Region 1's do.
//!
//! The amateur FM bands are planned region by region, and [`Band::here`]
//! gives the one where the listener stands.
//!
//! The shortwave broadcasting bands are allocated region by region, and three
//! of them only inside the Tropical Zone, so each carries its [`pieces`] and
//! [`allocation`] says what a band is where the listener stands.

use std::sync::OnceLock;

use super::settings::Demodulation;
use crate::geo::itu::{self, Region};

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

/// Where every shortwave band comes from.
const SHORTWAVE_SOURCE: &str = "ITU Radio Regulations, Article 5, the HF bands allocated to broadcasting (as ITU's Broadcasting bands page lists them, region by region); carriers on multiples of 5 kHz, ITU-R BS.597-1";

/// A shortwave broadcasting band: AM, 9 kHz wide (a broadcaster's channel
/// is 10 kHz, and a receiver's 9 kHz keeps the neighbour's carrier out),
/// carriers every 5 kHz, opening on its lowest.
macro_rules! shortwave_band {
    ($id:literal, $title:literal, $start_hz:expr) => {
        Band {
            id: $id,
            title: $title,
            mode: Demodulation::Am,
            bandwidth_hz: 9_000.0,
            step_hz: 5_000,
            start_hz: $start_hz,
            names_on_dial: false,
            source: SHORTWAVE_SOURCE,
            grid: || shortwave_grid($id),
        }
    };
}

/// An amateur band's voice segment, heard in single sideband: the lower
/// below 10 MHz, the upper from 10 MHz up and on 60 m, as every Region's band
/// plan has it. Amateurs talk anywhere in the segment, so its grid is only
/// the whole kilohertz across every Region's segment together, the steps
/// the arrows take where no voice is heard; where the listener's own segment
/// lies is the band plan's, by Region ([`crate::geo::bandplan`]). It opens on
/// Region 1's calling frequency, or the segment's low edge where there is
/// none.
macro_rules! ssb_band {
    ($id:literal, $title:literal, $mode:ident, $start_hz:expr) => {
        Band {
            id: $id,
            title: $title,
            mode: Demodulation::$mode,
            bandwidth_hz: 2_700.0,
            step_hz: 1_000,
            start_hz: $start_hz,
            names_on_dial: false,
            source: "the IARU band plans of Regions 1, 2 and 3",
            grid: || ssb_grid($id),
        }
    };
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
        id: "noaa",
        title: "NOAA Weather Radio",
        mode: Demodulation::Nfm,
        bandwidth_hz: 16_000.0,
        step_hz: 25_000,
        start_hz: 162_400_000,
        names_on_dial: true,
        source: "the National Weather Service, weather.gov/marine/wxradio: seven frequencies from 162.400 to 162.550 MHz",
        grid: noaa,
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
        id: "ham_2m_r2",
        title: "2 m",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 5_000,
        start_hz: 146_520_000,
        names_on_dial: false,
        source: "IARU Region 2 Band Plan, September 2020: 144-148 MHz, FM calling on 146.520 MHz; it sets no channels",
        grid: || amateur_grid("ssb_2", Region::Two, 5_000),
    },
    Band {
        id: "ham_2m_r3",
        title: "2 m",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 5_000,
        start_hz: 145_500_000,
        names_on_dial: false,
        source: "IARU Region 3 Band Plan, R3-004 Rev. 2, November 2024: 144-148 MHz; it sets no FM channels and no FM calling frequency, so it opens on Region 1's",
        grid: || amateur_grid("ssb_2", Region::Three, 5_000),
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
    Band {
        id: "ham_70cm_r2",
        title: "70 cm",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 12_500,
        start_hz: 446_000_000,
        names_on_dial: false,
        source: "IARU Region 2 Band Plan, September 2020: 420-450 MHz, its FM part left to each country; 446.000 MHz is the ARRL band plan's national simplex frequency",
        grid: || amateur_grid("ssb_70", Region::Two, 12_500),
    },
    Band {
        id: "ham_70cm_r3",
        title: "70 cm",
        mode: Demodulation::Nfm,
        bandwidth_hz: 12_500.0,
        step_hz: 12_500,
        start_hz: 433_500_000,
        names_on_dial: false,
        source: "IARU Region 3 Band Plan, R3-004 Rev. 2, November 2024: 430-440 MHz; it sets no FM channels and no FM calling frequency, so it opens on Region 1's",
        grid: || amateur_grid("ssb_70", Region::Three, 12_500),
    },
    shortwave_band!("sw_120", "120 m", 2_300_000),
    shortwave_band!("sw_90", "90 m", 3_200_000),
    shortwave_band!("sw_75", "75 m", 3_900_000),
    shortwave_band!("sw_60", "60 m", 4_750_000),
    shortwave_band!("sw_49", "49 m", 5_900_000),
    shortwave_band!("sw_41", "41 m", 7_200_000),
    shortwave_band!("sw_31", "31 m", 9_400_000),
    shortwave_band!("sw_25", "25 m", 11_600_000),
    shortwave_band!("sw_22", "22 m", 13_570_000),
    shortwave_band!("sw_19", "19 m", 15_100_000),
    shortwave_band!("sw_16", "16 m", 17_480_000),
    shortwave_band!("sw_15", "15 m", 18_900_000),
    shortwave_band!("sw_13", "13 m", 21_450_000),
    shortwave_band!("sw_11", "11 m", 25_670_000),
    ssb_band!("ssb_160", "160 m", Lsb, 1_843_000),
    ssb_band!("ssb_80", "80 m", Lsb, 3_600_000),
    ssb_band!("ssb_60", "60 m", Usb, 5_354_000),
    ssb_band!("ssb_40", "40 m", Lsb, 7_060_000),
    ssb_band!("ssb_20", "20 m", Usb, 14_125_000),
    ssb_band!("ssb_17", "17 m", Usb, 18_120_000),
    ssb_band!("ssb_15", "15 m", Usb, 21_151_000),
    ssb_band!("ssb_12", "12 m", Usb, 24_940_000),
    ssb_band!("ssb_10", "10 m", Usb, 28_320_000),
    ssb_band!("ssb_2", "2 m", Usb, 144_300_000),
    ssb_band!("ssb_70", "70 cm", Usb, 432_200_000),
];

/// The band named `id`.
pub fn band(id: &str) -> Option<&'static Band> {
    BANDS.iter().find(|b| b.id == id)
}

/// A stretch of a shortwave band, with where it is allocated.
#[derive(Debug)]
pub struct Piece {
    pub lo_khz: u32,
    pub hi_khz: u32,
    /// The Regions it is allocated to broadcasting in.
    pub regions: &'static [Region],
    /// Allocated only inside the Tropical Zone.
    pub tropics_only: bool,
}

/// What a shortwave band is, for a listener at a given place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Allocation {
    /// Allocated to broadcasting here, from `lo_khz` to `hi_khz`.
    Here { lo_khz: u32, hi_khz: u32 },
    /// Allocated in this Region, but only inside the Tropical Zone, and the
    /// place is outside it.
    TropicsOnly,
    /// Not allocated in this Region; these are the Regions it is.
    Elsewhere(Vec<Region>),
}

/// The pieces of a shortwave band; none for any other band.
pub fn pieces(band: &Band) -> &'static [Piece] {
    SHORTWAVE
        .iter()
        .find(|(id, _)| *id == band.id)
        .map_or(&[], |(_, p)| p)
}

/// What `band` is at `at` (latitude, longitude); None without a place, or
/// for a band that is not shortwave.
pub fn allocation(band: &Band, at: Option<(f64, f64)>) -> Option<Allocation> {
    let all = pieces(band);
    if all.is_empty() {
        return None;
    }
    let (lat, lon) = at?;
    let (region, tropical) = (itu::region(lat, lon), itu::tropical(lat, lon));
    let ours: Vec<&Piece> = all.iter().filter(|p| p.regions.contains(&region)).collect();
    let open: Vec<&&Piece> = ours
        .iter()
        .filter(|p| tropical || !p.tropics_only)
        .collect();
    if let (Some(lo), Some(hi)) = (
        open.iter().map(|p| p.lo_khz).min(),
        open.iter().map(|p| p.hi_khz).max(),
    ) {
        return Some(Allocation::Here {
            lo_khz: lo,
            hi_khz: hi,
        });
    }
    if !ours.is_empty() {
        return Some(Allocation::TropicsOnly);
    }
    let elsewhere = [Region::One, Region::Two, Region::Three]
        .into_iter()
        .filter(|r| all.iter().any(|p| p.regions.contains(r)))
        .collect();
    Some(Allocation::Elsewhere(elsewhere))
}

/// The shortwave broadcasting bands, lowest first.
pub fn shortwave() -> impl Iterator<Item = &'static Band> {
    BANDS.iter().filter(|b| !pieces(b).is_empty())
}

/// The whole kilohertz across an SSB band's widest segment.
fn ssb_grid(id: &str) -> Vec<Channel> {
    let w = crate::geo::bandplan::widest(id).expect("an SSB band is in the band plan");
    raster(w.lo_hz, 1_000, (w.hi_hz - w.lo_hz) / 1_000 + 1, |_| None)
}

/// The amateur SSB bands, lowest first.
pub fn ssb() -> impl Iterator<Item = &'static Band> {
    BANDS.iter().filter(|b| b.id.starts_with("ssb_"))
}

/// The grids, built once each on first use.
static GRIDS: [OnceLock<Vec<Channel>>; BANDS.len()] = [const { OnceLock::new() }; BANDS.len()];

/// Two frequencies within this are the same channel: 8.33 kHz channels fall
/// between whole hertz.
const SAME_HZ: u64 = 2;

impl Band {
    /// The band as it is at `position`: the amateur FM bands have a plan for
    /// each Region, every other band is the same everywhere. With no
    /// position, Region 1's.
    pub fn here(&'static self, position: Option<(f64, f64)>) -> &'static Band {
        let ids = match self.id {
            "ham_2m" => ["ham_2m", "ham_2m_r2", "ham_2m_r3"],
            "ham_70cm" => ["ham_70cm", "ham_70cm_r2", "ham_70cm_r3"],
            _ => return self,
        };
        let region = position.map_or(Region::One, |(lat, lon)| itu::region(lat, lon));
        band(ids[usize::from(region.number() - 1)]).unwrap_or(self)
    }

    /// Whether its source assigns the channels; false where they are only
    /// steps to tune by.
    pub fn assigned(&self) -> bool {
        !matches!(
            self.id,
            "ham_2m_r2" | "ham_2m_r3" | "ham_70cm_r2" | "ham_70cm_r3"
        )
    }

    /// Whether what is on its channels never stops: stations to compare, not
    /// conversations to follow.
    pub fn never_stops(&self) -> bool {
        self.id == "noaa"
    }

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

/// An amateur band from edge to edge, as the Region's plan draws it, every
/// `step_hz`: where the plan sets no FM channels, steps to tune by and not
/// channels anyone assigned.
fn amateur_grid(plan: &str, region: Region, step_hz: u64) -> Vec<Channel> {
    let (lo, hi) =
        crate::geo::bandplan::band_edges(plan, region).expect("the band is in the band plan");
    raster(lo, step_hz, (hi - lo) / step_hz + 1, |_| None)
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

/// NOAA Weather Radio's seven frequencies, 25 kHz apart, numbered upward.
/// Receivers also print WX numbers, in another order; the service says those
/// have no special significance, so these are only the keys that take them.
fn noaa() -> Vec<Channel> {
    raster(162_400_000, 25_000, 7, |i| Some((i + 1).to_string()))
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

const ALL: &[Region] = &[Region::One, Region::Two, Region::Three];
const ONE_THREE: &[Region] = &[Region::One, Region::Three];
const THREE: &[Region] = &[Region::Three];

const fn piece(lo_khz: u32, hi_khz: u32, regions: &'static [Region]) -> Piece {
    Piece {
        lo_khz,
        hi_khz,
        regions,
        tropics_only: false,
    }
}

const fn tropics(lo_khz: u32, hi_khz: u32) -> Piece {
    Piece {
        lo_khz,
        hi_khz,
        regions: ALL,
        tropics_only: true,
    }
}

/// The HF broadcasting allocations, band by band. 2300-2495, 3200-3400 and
/// 4750-5060 kHz are the tropical bands, broadcasting only inside the
/// Tropical Zone; 60 m stops either side of 5000 kHz, the standard
/// frequency. 75 m and the edges of 41 m are not Region 2's.
const SHORTWAVE: &[(&str, &[Piece])] = &[
    ("sw_120", &[tropics(2300, 2495)]),
    ("sw_90", &[tropics(3200, 3400)]),
    (
        "sw_75",
        &[piece(3900, 3950, THREE), piece(3950, 4000, ONE_THREE)],
    ),
    ("sw_60", &[tropics(4750, 4995), tropics(5005, 5060)]),
    ("sw_49", &[piece(5900, 6200, ALL)]),
    (
        "sw_41",
        &[
            piece(7200, 7300, ONE_THREE),
            piece(7300, 7400, ALL),
            piece(7400, 7450, ONE_THREE),
        ],
    ),
    ("sw_31", &[piece(9400, 9900, ALL)]),
    ("sw_25", &[piece(11600, 12100, ALL)]),
    ("sw_22", &[piece(13570, 13870, ALL)]),
    ("sw_19", &[piece(15100, 15800, ALL)]),
    ("sw_16", &[piece(17480, 17900, ALL)]),
    ("sw_15", &[piece(18900, 19020, ALL)]),
    ("sw_13", &[piece(21450, 21850, ALL)]),
    ("sw_11", &[piece(25670, 26100, ALL)]),
];

/// Every 5 kHz in a shortwave band's pieces, edges included, unnamed:
/// broadcasters name themselves on the air.
fn shortwave_grid(id: &str) -> Vec<Channel> {
    let mut khz: Vec<u32> = SHORTWAVE
        .iter()
        .filter(|(i, _)| *i == id)
        .flat_map(|(_, p)| p.iter())
        .flat_map(|p| (p.lo_khz.div_ceil(5) * 5..=p.hi_khz).step_by(5))
        .collect();
    khz.sort_unstable();
    khz.dedup();
    khz.into_iter()
        .map(|k| Channel {
            hz: u64::from(k) * 1000,
            name: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(b: &Band, hz: u64) -> Option<&str> {
        b.at(hz).and_then(|c| c.name.as_deref())
    }

    /// The seven frequencies the National Weather Service lists, by the key
    /// that takes them, and the band wide enough for the channels at its
    /// ends.
    #[test]
    fn weather_radio_has_its_seven_channels_in_order() {
        let b = band("noaa").expect("a band");
        let got: Vec<(u64, &str)> = b
            .channels()
            .iter()
            .map(|c| (c.hz, c.name.as_deref().unwrap()))
            .collect();
        assert_eq!(
            got,
            [
                (162_400_000, "1"),
                (162_425_000, "2"),
                (162_450_000, "3"),
                (162_475_000, "4"),
                (162_500_000, "5"),
                (162_525_000, "6"),
                (162_550_000, "7"),
            ]
        );
        assert_eq!(b.mode, Demodulation::Nfm);
        assert_eq!(b.edges(), Some((162_387_500.0, 162_562_500.0)));
        assert!(b.at(b.start_hz).is_some());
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

    /// Where each amateur FM band opens, and how far it goes, by where the
    /// station is.
    #[test]
    fn a_ham_fm_band_is_its_regions() {
        let opens = |id: &str, at| {
            let b = band(id).unwrap().here(at);
            let c = b.channels();
            let khz = |hz: u64| hz / 1000;
            (khz(b.start_hz), khz(c[0].hz), khz(c[c.len() - 1].hz))
        };
        for at in [None, Some(VIENNA)] {
            assert_eq!(opens("ham_2m", at), (145_500, 145_000, 145_800));
            assert_eq!(opens("ham_70cm", at), (433_500, 433_000, 439_587));
        }
        assert_eq!(opens("ham_2m", Some(NEW_YORK)), (146_520, 144_000, 148_000));
        assert_eq!(
            opens("ham_70cm", Some(NEW_YORK)),
            (446_000, 420_000, 450_000)
        );
        assert_eq!(opens("ham_2m", Some(TOKYO)), (145_500, 144_000, 148_000));
        assert_eq!(opens("ham_70cm", Some(TOKYO)), (433_500, 430_000, 440_000));
    }

    /// Region 1's designators are Region 1's: elsewhere a frequency has no
    /// name and the steps are not called channels. Other bands do not move.
    #[test]
    fn no_region_one_name_is_shown_elsewhere() {
        for id in ["ham_2m", "ham_70cm"] {
            assert!(band(id).unwrap().here(Some(VIENNA)).assigned());
            for at in [NEW_YORK, TOKYO] {
                let b = band(id).unwrap().here(Some(at));
                assert!(b.channels().iter().all(|c| c.name.is_none()), "{}", b.id);
                assert!(!b.assigned() && !b.names_on_dial, "{}", b.id);
            }
        }
        for b in BANDS.iter().filter(|b| !b.id.starts_with("ham_")) {
            assert_eq!(b.here(Some(NEW_YORK)).id, b.id);
            assert!(b.assigned(), "{}", b.id);
        }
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

    const VIENNA: (f64, f64) = (48.21, 16.37);
    const NEW_YORK: (f64, f64) = (40.71, -74.01);
    const TOKYO: (f64, f64) = (35.68, 139.69);
    const LAGOS: (f64, f64) = (6.52, 3.38);
    const MEXICO_CITY: (f64, f64) = (19.43, -99.13);

    fn sw(id: &str) -> &'static Band {
        band(id).unwrap_or_else(|| panic!("{id} is a band"))
    }

    fn here(lo_khz: u32, hi_khz: u32) -> Option<Allocation> {
        Some(Allocation::Here { lo_khz, hi_khz })
    }

    #[test]
    fn the_fourteen_bands_are_itus() {
        let got: Vec<(&str, &str, u64, u64)> = shortwave()
            .map(|b| {
                let c = b.channels();
                (b.id, b.title, c[0].hz / 1000, c[c.len() - 1].hz / 1000)
            })
            .collect();
        assert_eq!(
            got,
            [
                ("sw_120", "120 m", 2300, 2495),
                ("sw_90", "90 m", 3200, 3400),
                ("sw_75", "75 m", 3900, 4000),
                ("sw_60", "60 m", 4750, 5060),
                ("sw_49", "49 m", 5900, 6200),
                ("sw_41", "41 m", 7200, 7450),
                ("sw_31", "31 m", 9400, 9900),
                ("sw_25", "25 m", 11600, 12100),
                ("sw_22", "22 m", 13570, 13870),
                ("sw_19", "19 m", 15100, 15800),
                ("sw_16", "16 m", 17480, 17900),
                ("sw_15", "15 m", 18900, 19020),
                ("sw_13", "13 m", 21450, 21850),
                ("sw_11", "11 m", 25670, 26100),
            ]
        );
        assert!(shortwave().all(|b| b.mode == Demodulation::Am && b.step_hz == 5_000));
    }

    #[test]
    fn forty_one_metres_by_region() {
        let b = sw("sw_41");
        assert_eq!(allocation(b, Some(VIENNA)), here(7200, 7450));
        assert_eq!(allocation(b, Some(NEW_YORK)), here(7300, 7400));
        assert_eq!(allocation(b, Some(TOKYO)), here(7200, 7450));
    }

    #[test]
    fn seventy_five_metres_is_not_region_two() {
        let b = sw("sw_75");
        assert_eq!(allocation(b, Some(VIENNA)), here(3950, 4000));
        assert_eq!(allocation(b, Some(TOKYO)), here(3900, 4000));
        assert_eq!(
            allocation(b, Some(NEW_YORK)),
            Some(Allocation::Elsewhere(vec![Region::One, Region::Three]))
        );
    }

    #[test]
    fn the_tropical_bands_outside_the_tropics() {
        for id in ["sw_120", "sw_90", "sw_60"] {
            assert_eq!(
                allocation(sw(id), Some(VIENNA)),
                Some(Allocation::TropicsOnly),
                "{id}"
            );
            assert_eq!(
                allocation(sw(id), Some(NEW_YORK)),
                Some(Allocation::TropicsOnly),
                "{id}"
            );
        }
        assert_eq!(allocation(sw("sw_60"), Some(LAGOS)), here(4750, 5060));
        assert_eq!(allocation(sw("sw_90"), Some(MEXICO_CITY)), here(3200, 3400));
        assert_eq!(allocation(sw("sw_49"), Some(LAGOS)), here(5900, 6200));
    }

    #[test]
    fn without_a_place_nothing_is_assumed() {
        assert_eq!(allocation(sw("sw_41"), None), None);
        assert_eq!(allocation(sw("aviation"), Some(VIENNA)), None);
        assert!(pieces(sw("aviation")).is_empty());
    }

    #[test]
    fn the_grid_is_the_raster() {
        for b in shortwave() {
            for c in b.channels() {
                let khz = (c.hz / 1000) as u32;
                assert_eq!(c.hz % 5_000, 0, "{} {}", b.id, c.hz);
                assert!(
                    pieces(b)
                        .iter()
                        .any(|p| (p.lo_khz..=p.hi_khz).contains(&khz)),
                    "{} {khz} outside its pieces",
                    b.id
                );
                assert_eq!(c.name, None);
            }
        }
        // 5000 kHz is the standard frequency, between 60 m's two pieces.
        assert!(sw("sw_60").at(5_000_000).is_none());
        assert!(sw("sw_60").at(4_995_000).is_some() && sw("sw_60").at(5_005_000).is_some());
    }

    #[test]
    fn the_sideband_follows_the_convention() {
        let mode = |id| band(id).expect(id).mode;
        assert_eq!(mode("ssb_160"), Demodulation::Lsb);
        assert_eq!(mode("ssb_80"), Demodulation::Lsb);
        assert_eq!(mode("ssb_40"), Demodulation::Lsb);
        for id in ["ssb_60", "ssb_20", "ssb_17", "ssb_10", "ssb_2", "ssb_70"] {
            assert_eq!(mode(id), Demodulation::Usb, "{id}");
        }
    }

    #[test]
    fn ssb_bands_come_in_frequency_order() {
        let ids: Vec<&str> = ssb().map(|b| b.id).collect();
        let plan: Vec<&str> = crate::geo::bandplan::band_ids().collect();
        assert_eq!(ids, plan);
        let starts: Vec<u64> = ssb().map(|b| b.start_hz).collect();
        assert!(starts.windows(2).all(|w| w[0] < w[1]), "{starts:?}");
        for b in ssb() {
            let s = crate::geo::bandplan::phone(b.id, Region::One).unwrap();
            assert!((s.lo_hz..=s.hi_hz).contains(&b.start_hz), "{}", b.id);
            assert_eq!(b.bandwidth_hz, 2_700.0);
            let w = crate::geo::bandplan::widest(b.id).unwrap();
            let c = b.channels();
            assert_eq!((c[0].hz, c[c.len() - 1].hz), (w.lo_hz, w.hi_hz), "{}", b.id);
            assert!(c.windows(2).all(|p| p[1].hz - p[0].hz == 1_000));
            assert!(pieces(b).is_empty());
        }
    }
}
