// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The airports and their airband frequencies: which are near the listener,
//! and what each one's desk of frequencies is.
//!
//! **The data is OurAirports'** (ourairports.com), whose terms say: "All
//! data is released to the Public Domain, and comes with no guarantee of
//! accuracy or fitness for use." Volunteers keep it; nobody here has checked
//! it against an aeronautical information publication. `airports.tsv` is
//! only ever the output of `packaging/update-ourairports.sh` (POLICY.md,
//! rule 7), dated by the day it was fetched (rule 4), and a screen names it
//! wherever it shows a name from it.
//!
//! **A listed frequency is matched, never moved.** It is the Annex 10
//! channel whose name it is (118.035 is the 8.33 kHz channel on
//! 118.0333 MHz), or the channel on that very frequency; a frequency neither
//! names is kept as listed and is no channel (rule 2).
//!
//! **121.500 MHz is on every desk**, as ICAO Annex 10 Volume V makes it the
//! emergency channel everywhere, not because a file lists it.

pub const SOURCE: &str =
    "OurAirports (ourairports.com), public domain, \"no guarantee of accuracy or fitness for use\"";

/// An airport with at least one airband frequency.
#[derive(Clone, Debug, PartialEq)]
pub struct Airport {
    pub ident: &'static str,
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    /// OurAirports' kind: `large_airport`, `small_airport`, `heliport` ...
    pub kind: &'static str,
}

/// One frequency of a desk.
#[derive(Clone, Debug, PartialEq)]
pub struct Freq {
    /// The role as the file gives it (`TWR`, `GND`, `ATIS`, `A/D` ...), two
    /// joined with a slash where one frequency is listed for both.
    pub kind: String,
    pub description: String,
    /// The frequency as listed, MHz.
    pub listed_mhz: f64,
    /// The Annex 10 channel's frequency, Hz; None where the listed one is
    /// no channel.
    pub hz: Option<u64>,
    /// A broadcast that never stops (ATIS and the weather loops): watched
    /// and recorded, never followed.
    pub broadcast: bool,
}

/// An airport's frequencies, in the order a pilot meets them, the
/// emergency channel last.
#[derive(Clone, Debug, PartialEq)]
pub struct Desk {
    pub ident: &'static str,
    pub freqs: Vec<Freq>,
}

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::geo::sphere;
use crate::signal::listen::bands;
use crate::signal::watch::USABLE_SPAN;

const SNAPSHOT: &str = include_str!("airports.tsv");

/// The emergency channel, Hz (Annex 10 Volume V, 4.1.3.1.1).
pub const GUARD_HZ: u64 = 121_500_000;

/// The order a pilot meets the roles: on the ground, then up and away, the
/// broadcasts last. Any other kind comes after these, as listed.
const ROLE_ORDER: [&str; 10] = [
    "CLD", "DEL", "GND", "RMP", "TWR", "DIR", "APP", "DEP", "INFO", "ATIS",
];

/// The kind of the listener's own frequency, added to a desk.
pub const OWN_KIND: &str = "CUSTOM";

/// The desk with the listener's own frequency added last, so the desk's
/// own keep their indices: `listed_mhz` as typed, on channel `hz`.
pub fn with_own(desk: &Desk, listed_mhz: f64, hz: u64) -> Desk {
    let mut freqs: Vec<Freq> = desk
        .freqs
        .iter()
        .filter(|f| f.kind != OWN_KIND)
        .cloned()
        .collect();
    freqs.push(Freq {
        kind: OWN_KIND.to_string(),
        description: format!("your own frequency, not on {}'s list", desk.ident),
        listed_mhz,
        hz: Some(hz),
        broadcast: false,
    });
    Desk {
        ident: desk.ident,
        freqs,
    }
}

/// The kinds that are a broadcast running without a break.
const BROADCASTS: [&str; 3] = ["ATIS", "AWOS", "ASOS"];

/// The embedded file, read once.
struct Data {
    fetched: &'static str,
    airports: Vec<Airport>,
    /// Each airport's listed frequencies: kind, description, MHz.
    listed: Vec<Vec<(&'static str, &'static str, f64)>>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| parse(SNAPSHOT))
}

fn parse(text: &'static str) -> Data {
    let mut d = Data {
        fetched: "",
        airports: Vec::new(),
        listed: Vec::new(),
    };
    for line in text.lines() {
        if let Some(date) = line.strip_prefix("# fetched ") {
            d.fetched = date.trim();
            continue;
        }
        let f: Vec<&'static str> = line.split('\t').collect();
        match f.as_slice() {
            ["a", ident, name, lat, lon, kind] => {
                let (Ok(lat), Ok(lon)) = (lat.parse(), lon.parse()) else {
                    continue;
                };
                d.airports.push(Airport {
                    ident,
                    name,
                    lat,
                    lon,
                    kind,
                });
                d.listed.push(Vec::new());
            }
            ["f", kind, description, mhz] => {
                if let (Some(list), Ok(mhz)) = (d.listed.last_mut(), mhz.parse()) {
                    list.push((*kind, *description, mhz));
                }
            }
            _ => {}
        }
    }
    d
}

/// The day the embedded file was fetched, as its header says.
pub fn fetched() -> &'static str {
    data().fetched
}

/// Every airport in the embedded file.
pub fn airports() -> &'static [Airport] {
    &data().airports
}

/// The airports within `max_km` of the position, nearest first, at most `n`.
pub fn nearest(lat: f64, lon: f64, max_km: f64, n: usize) -> Vec<(f64, &'static Airport)> {
    let mut near: Vec<(f64, &'static Airport)> = airports()
        .iter()
        .map(|a| (sphere::distance_km((lat, lon), (a.lat, a.lon)), a))
        .filter(|(km, _)| *km <= max_km)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(n);
    near
}

/// The kinds a controller answers on: a tower, its ground and delivery, an
/// approach or area control, a radar.
const CONTROLLED: [&str; 15] = [
    "TWR", "TOWER", "GND", "CLD", "DEL", "CDC", "APP", "DIR", "DEP", "ARR", "ACC", "CNTR", "RDR",
    "GCA", "TCA",
];

/// The kinds a flight information service answers on, with no clearances
/// given.
const FLIGHT_INFORMATION: [&str; 5] = ["AFIS", "INFO", "FIS", "FIA", "A/G"];

/// What answers at airport `ident`: 2 a controller, 1 a flight
/// information service, 0 neither (an airstrip's common frequency, or
/// nothing listed).
pub fn tier(ident: &str) -> u8 {
    let d = data();
    d.airports
        .iter()
        .position(|a| a.ident == ident)
        .map_or(0, tier_at)
}

/// What answers at the file's airport `i`, as [`tier`].
fn tier_at(i: usize) -> u8 {
    let d = data();
    let has = |set: &[&str]| {
        d.listed[i]
            .iter()
            .any(|(k, _, _)| set.contains(&k.to_ascii_uppercase().as_str()))
    };
    if has(&CONTROLLED) {
        2
    } else if has(&FLIGHT_INFORMATION) {
        1
    } else {
        0
    }
}

/// The airports offered around a place: at most `n`, of every open one
/// within `max_km`.
pub struct Offered {
    /// Distance, km, and airport: the controlled first, then those with
    /// flight information, then the rest, each the nearer first.
    pub near: Vec<(f64, &'static Airport)>,
    /// How many open airports lie within reach, offered or not.
    pub within: usize,
}

/// The airports worth offering around (`lat`, `lon`): a closed field never,
/// and one a controller answers at before an airstrip nearer by.
pub fn offered(lat: f64, lon: f64, max_km: f64, n: usize) -> Offered {
    let d = data();
    let mut near: Vec<(u8, f64, &'static Airport)> = d
        .airports
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind != "closed")
        .map(|(i, a)| (i, sphere::distance_km((lat, lon), (a.lat, a.lon)), a))
        .filter(|(_, km, _)| *km <= max_km)
        .map(|(i, km, a)| (tier_at(i), km, a))
        .collect();
    near.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    let within = near.len();
    near.truncate(n);
    Offered {
        near: near.into_iter().map(|(_, km, a)| (km, a)).collect(),
        within,
    }
}

/// The desk of the airport `ident`; None for an ident the file does not hold.
pub fn desk(ident: &str) -> Option<Desk> {
    let d = data();
    let i = d.airports.iter().position(|a| a.ident == ident)?;
    let listed = d.listed[i]
        .iter()
        .map(|(k, desc, mhz)| (k.to_string(), desc.to_string(), *mhz))
        .collect();
    Some(arrange(d.airports[i].ident, listed))
}

/// The Annex 10 channel a listed frequency is: the one it names, or the one
/// on that very frequency.
pub fn channel_of(mhz: f64) -> Option<u64> {
    static NAMES: OnceLock<HashMap<String, u64>> = OnceLock::new();
    let air = bands::band("aviation")?;
    let names = NAMES.get_or_init(|| {
        let mut m = HashMap::new();
        for c in air.channels() {
            for n in c.name.iter().flat_map(|n| n.split(" / ")) {
                m.entry(n.to_string()).or_insert(c.hz);
            }
        }
        m
    });
    if let Some(&hz) = names.get(&format!("{mhz:.3}")) {
        return Some(hz);
    }
    air.at((mhz * 1e6).round() as u64).map(|c| c.hz)
}

fn rank(kind: &str) -> usize {
    let k = kind.to_ascii_uppercase();
    ROLE_ORDER
        .iter()
        .position(|r| *r == k)
        .unwrap_or(ROLE_ORDER.len())
}

/// A desk from an airport's listed frequencies (kind, description, MHz):
/// one tile per frequency, in the roles' order, the emergency channel last.
fn arrange(ident: &'static str, listed: Vec<(String, String, f64)>) -> Desk {
    // (kinds, description, listed MHz, channel)
    let mut tiles: Vec<(Vec<String>, String, f64, Option<u64>)> = Vec::new();
    for (kind, description, mhz) in listed {
        let hz = channel_of(mhz);
        if hz == Some(GUARD_HZ) {
            continue;
        }
        let same = |t: &&mut (Vec<String>, String, f64, Option<u64>)| match hz {
            Some(_) => t.3 == hz,
            None => t.3.is_none() && t.2 == mhz,
        };
        match tiles.iter_mut().find(same) {
            Some(t) => {
                if !t.0.contains(&kind) {
                    t.0.push(kind);
                }
            }
            None => tiles.push((vec![kind], description, mhz, hz)),
        }
    }
    let mut freqs: Vec<Freq> = tiles
        .into_iter()
        .map(|(mut kinds, description, listed_mhz, hz)| {
            kinds.sort_by_key(|k| rank(k));
            let broadcast = kinds
                .iter()
                .all(|k| BROADCASTS.contains(&k.to_ascii_uppercase().as_str()));
            Freq {
                kind: kinds.join("/"),
                description,
                listed_mhz,
                hz,
                broadcast,
            }
        })
        .collect();
    freqs.sort_by(|a, b| {
        let first = |f: &Freq| rank(f.kind.split('/').next().unwrap_or(""));
        first(a)
            .cmp(&first(b))
            .then(a.listed_mhz.total_cmp(&b.listed_mhz))
    });
    freqs.push(Freq {
        kind: "GUARD".to_string(),
        description: "emergency".to_string(),
        listed_mhz: 121.5,
        hz: Some(GUARD_HZ),
        broadcast: false,
    });
    Desk { ident, freqs }
}

/// How much a role weighs when the radio's window is placed: the tower
/// most, then the approach, the ground and the clearance, the emergency
/// channel and information, then the rest. A frequency listed for two roles
/// weighs as the heavier.
pub fn weight(kind: &str) -> u32 {
    kind.split('/')
        .map(|k| match k.to_ascii_uppercase().as_str() {
            // The listener's own outweighs every role together: the radio
            // is placed to hold it first.
            OWN_KIND => 100,
            "TWR" => 5,
            "APP" | "DIR" => 4,
            "GND" | "CLD" | "DEL" => 3,
            "GUARD" | "INFO" => 2,
            _ => 1,
        })
        .max()
        .unwrap_or(1)
}

/// Half the width a channel is measured over, Hz: the aviation band's.
fn half_width_hz() -> f64 {
    bands::band("aviation").map_or(2_500.0, |b| b.bandwidth_hz / 2.0)
}

/// The radio's usable span, low and high edge in Hz, placed over the desk
/// at `rate_hz`; None when no frequency on the desk is a channel.
///
/// The span is laid from each channel in turn as its low edge and the one
/// holding the most weight wins, the lower on a tie. The radio then sits
/// where every channel so held stays inside and the nearest channel is as
/// far from its DC as it can be: the radio's own offset there is no signal.
pub fn window(desk: &Desk, rate_hz: f64) -> Option<(f64, f64)> {
    let half = half_width_hz();
    let usable = USABLE_SPAN * rate_hz / 2.0;
    let mut chans: Vec<(f64, u32)> = desk
        .freqs
        .iter()
        .filter_map(|f| f.hz.map(|hz| (hz as f64, weight(&f.kind))))
        .collect();
    chans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let reach = 2.0 * (usable - half);
    let mut best: Option<(u32, f64, f64)> = None;
    for &(lo, _) in &chans {
        let mut held = chans
            .iter()
            .filter(|(hz, _)| *hz >= lo && *hz <= lo + reach);
        let got: u32 = held.clone().map(|(_, w)| w).sum();
        let top = held.next_back().map_or(lo, |(hz, _)| *hz);
        if best.is_none_or(|(w, _, _)| got > w) {
            best = Some((got, lo, top));
        }
    }
    let (_, lo, hi) = best?;
    // Every centre from here to there keeps the held channels inside.
    let (from, to) = (hi - usable + half, lo + usable - half);
    let middle = (from + to) / 2.0;
    let clearance = |c: f64| {
        chans
            .iter()
            .map(|(hz, _)| (hz - c).abs())
            .fold(f64::INFINITY, f64::min)
    };
    let steps = (((to - from) / 1_000.0).ceil() as usize).max(1);
    let mut centre = middle;
    let mut clear = clearance(middle);
    for i in 0..=steps {
        let c = from + (to - from) * i as f64 / steps as f64;
        let d = clearance(c);
        let better = d > clear + 0.5
            || ((d - clear).abs() <= 0.5 && (c - middle).abs() < (centre - middle).abs());
        if better {
            centre = c;
            clear = d;
        }
    }
    Some((centre - usable, centre + usable))
}

/// Where the radio sits to watch the desk at `rate_hz`.
pub fn centre_for_desk(desk: &Desk, rate_hz: f64) -> Option<f64> {
    window(desk, rate_hz).map(|(lo, hi)| (lo + hi) / 2.0)
}

/// Whether each frequency on the desk is inside the usable span of a radio
/// at `centre_hz` running at `rate_hz`, as the band watch counts one in.
pub fn inside(desk: &Desk, centre_hz: f64, rate_hz: f64) -> Vec<bool> {
    let half = half_width_hz();
    let usable = USABLE_SPAN * rate_hz / 2.0;
    desk.freqs
        .iter()
        .map(|f| {
            f.hz.is_some_and(|hz| (hz as f64 - centre_hz).abs() + half <= usable)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::watch::DC_CLEARANCE_HZ;

    fn freq(kind: &str, mhz: f64) -> (String, String, f64) {
        (kind.to_string(), String::new(), mhz)
    }

    /// Vienna as OurAirports lists it, 118.52 (no channel) included.
    fn vienna() -> Desk {
        arrange(
            "LOWW",
            [
                ("CLD", 122.125),
                ("GND", 121.600),
                ("RMP", 131.625),
                ("TWR", 119.400),
                ("DIR", 119.800),
                ("APP", 134.675),
                ("INFO", 118.52),
                ("ATIS", 121.730),
                ("ATIS", 122.955),
            ]
            .into_iter()
            .map(|(k, mhz)| freq(k, mhz))
            .collect(),
        )
    }

    fn inside_kinds(d: &Desk, rate: f64) -> Vec<String> {
        let c = centre_for_desk(d, rate).unwrap();
        d.freqs
            .iter()
            .zip(inside(d, c, rate))
            .filter(|(_, i)| *i)
            .map(|(f, _)| f.kind.clone())
            .collect()
    }

    #[test]
    fn twenty_megahertz_holds_every_channel_of_vienna() {
        let got = inside_kinds(&vienna(), 20e6);
        assert_eq!(
            got,
            ["CLD", "GND", "RMP", "TWR", "DIR", "APP", "ATIS", "ATIS", "GUARD"]
        );
    }

    #[test]
    fn ten_megahertz_leaves_out_the_radar_and_the_ramp() {
        let got = inside_kinds(&vienna(), 10e6);
        assert_eq!(got, ["CLD", "GND", "TWR", "DIR", "ATIS", "ATIS", "GUARD"]);
    }

    #[test]
    fn a_narrow_radio_takes_the_heaviest_group_and_ties_go_low() {
        // 730 kHz holds the tower with the director (5 + 4), or the
        // emergency channel, ground, an ATIS and clearance (2 + 3 + 1 + 3):
        // a tie, and the lower is taken.
        assert_eq!(inside_kinds(&vienna(), 912e3), ["TWR", "DIR"]);
    }

    #[test]
    fn no_channel_is_on_dc() {
        let d = vienna();
        for rate in [20e6, 10e6, 2.4e6, 912e3] {
            let c = centre_for_desk(&d, rate).unwrap();
            for (f, i) in d.freqs.iter().zip(inside(&d, c, rate)) {
                if i {
                    let off = (f.hz.unwrap() as f64 - c).abs();
                    assert!(
                        off >= DC_CLEARANCE_HZ,
                        "{} at {rate}: {off} Hz from DC",
                        f.kind
                    );
                }
            }
        }
    }

    #[test]
    fn the_window_is_the_usable_span() {
        let (lo, hi) = window(&vienna(), 10e6).unwrap();
        assert!((hi - lo - USABLE_SPAN * 10e6).abs() < 1.0);
    }

    #[test]
    fn a_frequency_that_is_no_channel_is_never_inside() {
        let d = vienna();
        let i = d.freqs.iter().position(|f| f.kind == "INFO").unwrap();
        assert!(!inside(&d, 119_000_000.0, 20e6)[i]);
    }

    #[test]
    fn the_roles_weigh_as_the_desk_needs() {
        assert_eq!(weight("TWR"), 5);
        assert_eq!(weight("APP"), 4);
        assert_eq!(weight("DIR"), 4);
        assert_eq!(weight("GND"), 3);
        assert_eq!(weight("GUARD"), 2);
        assert_eq!(weight("ATIS"), 1);
        assert_eq!(weight("TWR/APP"), 5);
        assert_eq!(weight("A/D"), 1);
    }

    #[test]
    fn a_desk_of_no_channels_has_no_window() {
        let d = Desk {
            ident: "XXAA",
            freqs: vec![],
        };
        assert_eq!(window(&d, 10e6), None);
    }

    #[test]
    fn the_file_says_where_it_came_from() {
        let head: Vec<&str> = SNAPSHOT
            .lines()
            .take_while(|l| l.starts_with('#'))
            .collect();
        assert!(head.iter().any(|l| l.contains("OurAirports")));
        assert!(head.iter().any(|l| l.contains("Public Domain")));
        assert_eq!(
            head.iter().filter(|l| l.starts_with("# sha256 ")).count(),
            2
        );
        assert_eq!(fetched().len(), 10, "a date as 2026-12-06: {:?}", fetched());
    }

    #[test]
    fn vienna_has_its_tower() {
        let d = desk("LOWW").expect("Vienna is in the file");
        assert!(d
            .freqs
            .iter()
            .any(|f| f.kind == "TWR" && f.hz == Some(119_400_000)));
    }

    #[test]
    fn a_desk_is_in_the_order_a_pilot_meets_it() {
        let d = arrange(
            "XXAA",
            vec![
                freq("ATIS", 121.730),
                freq("APP", 134.675),
                freq("CTAF", 122.900),
                freq("TWR", 119.400),
                freq("GND", 121.600),
                freq("CLD", 122.125),
            ],
        );
        let kinds: Vec<&str> = d.freqs.iter().map(|f| f.kind.as_str()).collect();
        assert_eq!(kinds, ["CLD", "GND", "TWR", "APP", "ATIS", "CTAF", "GUARD"]);
        let guard = d.freqs.last().unwrap();
        assert_eq!(guard.hz, Some(121_500_000));
        assert_eq!(guard.description, "emergency");
    }

    #[test]
    fn the_files_own_emergency_line_is_not_a_second_guard() {
        let d = arrange("XXAA", vec![freq("EMERG", 121.5), freq("TWR", 119.4)]);
        let kinds: Vec<&str> = d.freqs.iter().map(|f| f.kind.as_str()).collect();
        assert_eq!(kinds, ["TWR", "GUARD"]);
    }

    #[test]
    fn one_frequency_listed_twice_is_one_tile() {
        let d = arrange("XXAA", vec![freq("APP", 118.25), freq("TWR", 118.25)]);
        assert_eq!(d.freqs[0].kind, "TWR/APP");
        assert_eq!(d.freqs.len(), 2);
    }

    #[test]
    fn a_frequency_off_the_raster_is_not_a_channel() {
        let d = arrange(
            "XXAA",
            vec![
                freq("INFO", 118.52),
                freq("TWR", 118.035),
                freq("APP", 122.95),
            ],
        );
        let hz = |k: &str| d.freqs.iter().find(|f| f.kind == k).unwrap().hz;
        assert_eq!(hz("INFO"), None);
        assert_eq!(hz("TWR"), Some(118_033_333));
        assert_eq!(hz("APP"), Some(122_950_000));
        let info = d.freqs.iter().find(|f| f.kind == "INFO").unwrap();
        assert_eq!(info.listed_mhz, 118.52);
    }

    #[test]
    fn broadcasts_are_marked() {
        let d = arrange(
            "XXAA",
            vec![
                freq("ATIS", 121.73),
                freq("AWOS", 118.05),
                freq("asos", 118.1),
                freq("TWR", 119.4),
            ],
        );
        let b = |k: &str| d.freqs.iter().find(|f| f.kind == k).unwrap().broadcast;
        assert!(b("ATIS") && b("AWOS") && b("asos"));
        assert!(!b("TWR") && !b("GUARD"));
    }

    #[test]
    fn the_nearest_come_nearest_first_within_reach() {
        let near = nearest(48.21, 16.37, 150.0, 6);
        assert_eq!(near.first().map(|(_, a)| a.ident), Some("LOWW"));
        assert!(near.len() <= 6 && near.len() > 1);
        assert!(near.iter().all(|(km, _)| *km <= 150.0));
        assert!(near.windows(2).all(|w| w[0].0 <= w[1].0));
    }

    /// Pécs, the city: a closed field 50 km off, airstrips with a CTAF
    /// nearer than Osijek's approach, Budapest 150 km away.
    const PECS: (f64, f64) = (46.07, 18.23);

    #[test]
    fn a_closed_field_is_never_offered() {
        let o = offered(PECS.0, PECS.1, 250.0, usize::MAX);
        assert!(o.near.iter().all(|(_, a)| a.kind != "closed"));
        assert!(!o.near.iter().any(|(_, a)| a.ident == "HU-0077"));
        assert_eq!(o.within, o.near.len());
    }

    #[test]
    fn controlled_airports_come_first_then_flight_information_then_the_rest() {
        let o = offered(PECS.0, PECS.1, 250.0, usize::MAX);
        let tiers: Vec<u8> = o.near.iter().map(|(_, a)| tier(a.ident)).collect();
        assert!(tiers.windows(2).all(|w| w[0] >= w[1]), "{tiers:?}");
        let at = |id: &str| o.near.iter().position(|(_, a)| a.ident == id).unwrap();
        assert!(
            at("LHBP") < at("LHKV"),
            "Budapest's approach before an airstrip"
        );
        assert!(at("LHPP") < at("LHKV"), "Pécs's AFIS before an airstrip");
        assert!(at("LDOS") < at("LHPP"), "Osijek's tower before Pécs's AFIS");
        // Within a tier, the nearer first.
        let first: Vec<f64> = o
            .near
            .iter()
            .filter(|(_, a)| tier(a.ident) == 2)
            .map(|(km, _)| *km)
            .collect();
        assert!(first.windows(2).all(|w| w[0] <= w[1]));
        // Eight offered of the many within reach.
        let eight = offered(PECS.0, PECS.1, 250.0, 8);
        assert_eq!(eight.near.len(), 8);
        assert_eq!(eight.within, o.within);
        assert!(eight.near.iter().any(|(_, a)| a.ident == "LHBP"));
    }

    #[test]
    fn nowhere_near_anything_is_an_empty_list() {
        assert!(nearest(0.0, -30.0, 150.0, 6).is_empty());
    }

    #[test]
    fn an_unknown_ident_is_no_desk() {
        assert_eq!(desk("NOPE"), None);
    }
}
