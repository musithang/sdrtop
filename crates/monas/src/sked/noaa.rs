// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The NOAA Weather Radio transmitters: where each one is, on which of the
//! seven channels, and the counties it serves.
//!
//! **The data is the National Weather Service's**, the file behind the
//! station listing on weather.gov/nwr, whose pages are "in the public
//! domain, unless specifically noted otherwise". `noaa.tsv` is only ever the
//! output of `packaging/update-noaa.sh` (POLICY.md, rule 7), dated by the
//! day it was fetched (rule 4). The file's word on whether a transmitter is
//! in service is left out: it changes by the hour, and a snapshot of it
//! would be wrong most days.
//!
//! **A frequency does not name its transmitter.** Over a thousand share
//! seven channels, so what this module gives for a place is the nearest one
//! listed on each, and a screen says so; it is not what was heard (rule 3).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::geo::sphere;
use crate::signal::listen::bands;

pub const SOURCE: &str = "the National Weather Service's station listing (weather.gov/nwr)";

/// How far a transmitter is still offered as a channel's likely one, km.
/// The service gives about 40 miles (64 km) of reliable reception over level
/// ground; a good aerial on a good day hears several times that. Ours, not
/// the service's: past it a name would be a guess with nothing behind it.
pub const REACH_KM: f64 = 400.0;

/// One transmitter of the network.
#[derive(Clone, Debug, PartialEq)]
pub struct Transmitter {
    pub call: &'static str,
    /// The place it is named after.
    pub site: &'static str,
    /// Its state or territory, by the two letters of the post.
    pub state: &'static str,
    pub hz: u64,
    pub lat: f64,
    pub lon: f64,
    pub watts: f64,
    /// The counties it serves, by the six digits its messages name them
    /// with: a part of the county (0 for all of it), the state, the county.
    pub codes: Vec<&'static str>,
}

impl Transmitter {
    /// The names of the counties it serves, each once, in alphabetical
    /// order.
    pub fn counties(&self) -> Vec<&'static str> {
        let mut names: Vec<_> = self
            .codes
            .iter()
            .filter_map(|c| county(c).map(|c| c.name))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }
}

/// A county, or what stands for one: a parish, a borough, an island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct County {
    pub name: &'static str,
    pub state: &'static str,
}

/// A transmitter as seen from a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub km: f64,
    /// The way to it, degrees clockwise from north.
    pub bearing_deg: f64,
    pub transmitter: &'static Transmitter,
}

const SNAPSHOT: &str = include_str!("noaa.tsv");

/// The embedded listing, read once.
struct Data {
    fetched: &'static str,
    transmitters: Vec<Transmitter>,
    /// By the state's and the county's five digits.
    counties: HashMap<&'static str, County>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| parse(SNAPSHOT).expect("the embedded listing is well formed"))
}

/// The snapshot: `#` header lines, one of them `# fetched YYYY-MM-DD`; `c`
/// rows (five digits, state, name); `t` rows (call, Hz, latitude, longitude,
/// watts, state, site, codes with a space between), tab separated.
fn parse(text: &'static str) -> Option<Data> {
    let mut fetched = None;
    let (mut transmitters, mut counties) = (Vec::new(), HashMap::new());
    for line in text.lines() {
        if line.starts_with('#') {
            fetched = line.strip_prefix("# fetched ").or(fetched);
            continue;
        }
        let f: Vec<&'static str> = line.split('\t').collect();
        match f.as_slice() {
            ["c", code, state, name] => {
                counties.insert(*code, County { name, state });
            }
            ["t", call, hz, lat, lon, watts, state, site, codes] => {
                transmitters.push(Transmitter {
                    call,
                    site,
                    state,
                    hz: hz.parse().ok()?,
                    lat: lat.parse().ok()?,
                    lon: lon.parse().ok()?,
                    watts: watts.parse().ok()?,
                    codes: codes.split(' ').collect(),
                });
            }
            _ => return None,
        }
    }
    Some(Data {
        fetched: fetched?,
        transmitters,
        counties,
    })
}

/// The day the embedded listing was fetched, as its header says.
pub fn fetched() -> &'static str {
    data().fetched
}

/// The state or territory a message's six digits are in, by its two letters
/// of the post; None for the sea's and any other the listing does not have.
pub fn state(code: &str) -> Option<&'static str> {
    if code.len() != 6 {
        return None;
    }
    let digits = code.get(1..3)?;
    let mut in_it = data()
        .counties
        .iter()
        .filter(|(k, _)| k.starts_with(digits));
    in_it.next().map(|(_, c)| c.state)
}

/// Every transmitter in the embedded listing.
pub fn transmitters() -> &'static [Transmitter] {
    &data().transmitters
}

/// The county a message's six digits name, whichever part of it they mean;
/// None for a code the listing does not have.
pub fn county(code: &str) -> Option<County> {
    if code.len() != 6 {
        return None;
    }
    data().counties.get(code.get(1..)?).copied()
}

/// The transmitters within `max_km` of the position, nearest first.
pub fn within(lat: f64, lon: f64, max_km: f64) -> Vec<Near> {
    let here = (lat, lon);
    let mut near: Vec<Near> = transmitters()
        .iter()
        .map(|t| Near {
            km: sphere::distance_km(here, (t.lat, t.lon)),
            bearing_deg: sphere::bearing_deg(here, (t.lat, t.lon)),
            transmitter: t,
        })
        .filter(|n| n.km <= max_km)
        .collect();
    near.sort_by(|a, b| a.km.total_cmp(&b.km));
    near
}

/// The nearest transmitter listed on each of the seven channels, lowest
/// first; None on a channel with none within [`REACH_KM`].
pub fn likely(lat: f64, lon: f64) -> Vec<Option<Near>> {
    nearest_on_each(&within(lat, lon, REACH_KM))
}

/// The same from a list already made, nearest first.
pub fn nearest_on_each(near: &[Near]) -> Vec<Option<Near>> {
    bands::band("noaa")
        .map_or(&[][..], |b| b.channels())
        .iter()
        .map(|c| near.iter().find(|n| n.transmitter.hz == c.hz).copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between Peoria and Bloomington, Illinois.
    const ILLINOIS: (f64, f64) = (40.5, -89.4);

    /// A header may name a whole state (county 000), and the sea has codes
    /// of its own, which are not on the list.
    #[test]
    fn a_state_is_named_by_its_digits_and_the_sea_is_not() {
        assert_eq!(state("017000"), Some("IL"));
        assert_eq!(state("017143"), Some("IL"));
        assert_eq!(state("077555"), None);
        assert_eq!(state("17143"), None);
    }

    #[test]
    fn a_broken_listing_is_refused() {
        assert!(parse("t\tWXJ71\tx\t1\t2\t3\tIL\tPeoria\t017143\n").is_none());
        assert!(parse("# fetched 2026-12-23\nnonsense\n").is_none());
        assert!(parse("c\t17143\tIL\tPeoria\n").is_none(), "no date");
        assert!(parse("# fetched 2026-12-23\nc\t17143\tIL\tPeoria\n").is_some());
    }

    /// Checked against the same file read apart from this code.
    #[test]
    fn each_channel_has_its_nearest_transmitter() {
        let got: Vec<(&str, f64, f64)> = likely(ILLINOIS.0, ILLINOIS.1)
            .iter()
            .map(|n| n.expect("Illinois hears all seven"))
            .map(|n| (n.transmitter.call, n.km.round(), n.bearing_deg.round()))
            .collect();
        assert_eq!(
            got,
            [
                ("WXJ75", 80.0, 183.0),
                ("WXL22", 89.0, 349.0),
                ("WXK24", 87.0, 51.0),
                ("WXJ71", 20.0, 315.0),
                ("WXJ92", 109.0, 266.0),
                ("KZZ65", 31.0, 95.0),
                ("WXJ76", 92.0, 118.0),
            ]
        );
    }

    #[test]
    fn far_from_the_network_no_channel_is_given_a_name() {
        let got = likely(47.5, 19.0);
        assert_eq!(got.len(), 7);
        assert!(got.iter().all(Option::is_none));
    }

    #[test]
    fn a_transmitter_names_the_counties_it_serves() {
        let peoria = transmitters().iter().find(|t| t.call == "WXJ71").unwrap();
        assert_eq!((peoria.site, peoria.state), ("Peoria", "IL"));
        assert_eq!((peoria.hz, peoria.watts), (162_475_000, 1000.0));
        assert_eq!(
            peoria.counties(),
            [
                "Fulton", "Knox", "Marshall", "Mason", "McLean", "Peoria", "Stark", "Tazewell",
                "Woodford"
            ]
        );
    }

    /// A message may mean a part of a county by its first digit; the county
    /// is the same.
    #[test]
    fn a_part_of_a_county_is_named_by_the_county() {
        let cochise = Some(County {
            name: "Cochise",
            state: "AZ",
        });
        assert_eq!(county("004003"), cochise);
        assert_eq!(county("104003"), cochise);
        assert_eq!(county("099999"), None);
        assert_eq!(county("04003"), None);
        assert_eq!(county("0é03"), None);
    }

    /// The whole listing: every transmitter on one of the seven channels,
    /// on the globe, serving counties the listing names.
    #[test]
    fn the_embedded_listing_holds_together() {
        let band = bands::band("noaa").unwrap();
        assert!(transmitters().len() > 1000, "{}", transmitters().len());
        for t in transmitters() {
            assert!(band.at(t.hz).is_some(), "{t:?}");
            assert!(t.lat.abs() <= 90.0 && t.lon.abs() <= 180.0, "{t:?}");
            assert!(t.watts > 0.0 && !t.site.is_empty(), "{t:?}");
            assert!(!t.codes.is_empty(), "{t:?}");
            assert!(t.codes.iter().all(|c| county(c).is_some()), "{t:?}");
        }
        assert_eq!(fetched().len(), "2026-12-23".len());
    }
}
