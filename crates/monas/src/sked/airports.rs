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

const SNAPSHOT: &str = include_str!("airports.tsv");

/// The emergency channel, Hz (Annex 10 Volume V, 4.1.3.1.1).
pub const GUARD_HZ: u64 = 121_500_000;

/// The order a pilot meets the roles: on the ground, then up and away, the
/// broadcasts last. Any other kind comes after these, as listed.
const ROLE_ORDER: [&str; 10] = [
    "CLD", "DEL", "GND", "RMP", "TWR", "DIR", "APP", "DEP", "INFO", "ATIS",
];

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
fn channel_of(mhz: f64) -> Option<u64> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn freq(kind: &str, mhz: f64) -> (String, String, f64) {
        (kind.to_string(), String::new(), mhz)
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

    #[test]
    fn nowhere_near_anything_is_an_empty_list() {
        assert!(nearest(0.0, -30.0, 150.0, 6).is_empty());
    }

    #[test]
    fn an_unknown_ident_is_no_desk() {
        assert_eq!(desk("NOPE"), None);
    }
}
