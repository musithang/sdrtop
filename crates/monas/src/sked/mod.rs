// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The shortwave broadcasters' schedule: who is scheduled on which
//! frequency, when, in what language, aimed where, and from which
//! transmitter site.
//!
//! **The schedule is EiBi's**, Eike Bierwirth's lists (eibispace.de), whose
//! README says: "All my frequency lists are free of cost, and any person is
//! absolutely free to download, use, copy, or distribute these files or to
//! use them within third-party software." Embedded, so a station is named
//! with no request at run time, and filtered to the broadcasts inside the
//! shortwave broadcasting bands (utility stations, jammers, inactive lines,
//! alternative frequencies and the other season's lines left out).
//!
//! **Generated, not typed** (POLICY.md, rule 7). `eibi.tsv` is only ever the
//! output of `packaging/update-eibi.sh`, which downloads a season's
//! `sked-<season>.csv` and the README and runs the generator in `eibi`
//! (test code), which reads the README's language, country and transmitter
//! site tables and resolves every line against them.
//!
//! **A schedule is intent, not the air** (rule 3). AM carries no name: what
//! this module says is what a broadcaster planned, dated by its season and
//! the day it was fetched (rule 4), and a screen shows it as the schedule,
//! never as something heard. A site the README gives no place for is None,
//! never a guess.
//!
//! **The airports are a neighbour, not a schedule**: [`airports`] holds
//! OurAirports' airports and their airband frequencies, generated the same
//! way by `packaging/update-ourairports.sh`.
//!
//! **The weather transmitters are another**: [`noaa`] holds the National
//! Weather Service's listing of its NOAA Weather Radio transmitters, by
//! `packaging/update-noaa.sh`.
//!
//! **The beacons are a rotation, not a list**: [`ncdxf`] says which of the
//! NCDXF/IARU beacons sends on which frequency at a given second.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::export::provenance::civil_from_days;

pub mod airports;
pub mod ncdxf;
pub mod noaa;
mod season;

#[cfg(test)]
mod eibi;
#[cfg(test)]
mod nwr;
#[cfg(test)]
mod ourairports;

#[cfg(test)]
pub(crate) use season::utc;
pub use season::{season_at, Season};

/// On which days a broadcast goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Days {
    /// Every day.
    Every,
    /// These days of the week, bit 0 Monday to bit 6 Sunday.
    Weekdays(u8),
    /// Irregularly, or on a rule the schedule only describes (the first
    /// Saturday of the month, Ramadan, tentatively): counted as on, and said.
    Irregular,
    /// On this one date of the season.
    On { day: u8, month: u8 },
}

/// Where a broadcast is sent from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub name: &'static str,
    /// The ITU code of the country the site is in.
    pub country: &'static str,
    pub lat: f64,
    pub lon: f64,
}

/// One scheduled broadcast.
#[derive(Clone, Debug, PartialEq)]
pub struct Broadcast {
    pub khz: f32,
    /// Minutes after midnight UTC; an end at or before the start runs past
    /// midnight.
    pub start_min: u16,
    pub end_min: u16,
    pub days: Days,
    /// The first and last day (day, month) for a broadcast that runs for
    /// part of the season only.
    pub from: Option<(u8, u8)>,
    pub until: Option<(u8, u8)>,
    /// The ITU code of the station's home country.
    pub country: &'static str,
    pub station: &'static str,
    /// The language's name; empty where the schedule gives none.
    pub language: &'static str,
    /// The target area's code: `Eu`, `CEu`, `FE`, or an ITU country code.
    pub target: &'static str,
    /// None where the schedule names no site, or names one without a place.
    pub site: Option<Site>,
}

impl Broadcast {
    /// Whether the broadcast is scheduled on air at `at`.
    pub fn on_air(&self, at: SystemTime) -> bool {
        let secs = at
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let today = secs.div_euclid(DAY);
        let minute = (secs.rem_euclid(DAY) / 60) as u16;
        let (start, end) = (self.start_min, self.end_min);
        let began = if start < end {
            (start..end).contains(&minute).then_some(today)
        } else if minute >= start {
            Some(today)
        } else if minute < end {
            Some(today - 1)
        } else {
            None
        };
        began.is_some_and(|day| self.goes_out_on(day))
    }

    /// Whether the broadcast goes out on the day `day` days after 1970-01-01.
    fn goes_out_on(&self, day: i64) -> bool {
        let (_, month, date) = civil_from_days(day);
        let here = (month as u8, date as u8);
        let within = match (self.from, self.until) {
            (Some((fd, fm)), Some((ud, um))) => {
                let (from, until) = ((fm, fd), (um, ud));
                if from <= until {
                    (from..=until).contains(&here)
                } else {
                    here >= from || here <= until
                }
            }
            _ => true,
        };
        // 1970-01-01 was a Thursday, day 3 counting Monday as 0.
        let weekday = (day + 3).rem_euclid(7) as u8;
        within
            && match self.days {
                Days::Every | Days::Irregular => true,
                Days::Weekdays(mask) => mask & (1 << weekday) != 0,
                Days::On { day, month } => here == (month, day),
            }
    }
}

/// The schedule as embedded.
#[derive(Debug)]
pub struct Schedule {
    pub season: Season,
    /// The day the schedule was fetched, `YYYY-MM-DD`.
    pub fetched: &'static str,
    pub broadcasts: Vec<Broadcast>,
    countries: Vec<(&'static str, &'static str)>,
}

impl Schedule {
    /// The broadcasts between `lo_khz` and `hi_khz` scheduled on air at
    /// `at`, by frequency.
    pub fn on_air(&self, lo_khz: f32, hi_khz: f32, at: SystemTime) -> Vec<&Broadcast> {
        let mut on: Vec<&Broadcast> = self
            .broadcasts
            .iter()
            .filter(|b| (lo_khz..=hi_khz).contains(&b.khz) && b.on_air(at))
            .collect();
        on.sort_by(|a, b| a.khz.total_cmp(&b.khz));
        on
    }

    /// What a target code names, in the README's words: an area of its
    /// table III, one with a compass prefix (`SEu` is South Europe), or a
    /// country by its ITU code; None for a code it does not give.
    pub fn target(&self, code: &str) -> Option<String> {
        let area = |c: &str| TARGETS.iter().find(|(t, _)| *t == c).map(|&(_, w)| w);
        if let Some(words) = area(code) {
            return Some(words.to_string());
        }
        let prefixed = PREFIXES.iter().find_map(|&(p, word)| {
            let rest = code.strip_prefix(p)?;
            area(rest)
                .filter(|_| !rest.is_empty())
                .map(|w| format!("{word} {w}"))
        });
        prefixed.or_else(|| self.country(code).map(str::to_string))
    }

    /// The country's name, by its ITU code.
    pub fn country(&self, code: &str) -> Option<&'static str> {
        self.countries
            .iter()
            .find(|(c, _)| *c == code)
            .map(|&(_, name)| name)
    }
}

const SNAPSHOT: &str = include_str!("eibi.tsv");

const DAY: i64 = 86_400;

/// The embedded schedule, read once.
pub fn schedule() -> &'static Schedule {
    static SCHEDULE: OnceLock<Schedule> = OnceLock::new();
    SCHEDULE.get_or_init(|| parse(SNAPSHOT).expect("the embedded schedule is well formed"))
}

/// The snapshot: `#` header lines, two of them `# season B26` and
/// `# fetched YYYY-MM-DD`; `c` rows (code, country name); `b` rows (kHz,
/// start, end, days, from, until, country, station, language, target, site
/// name, site country, latitude, longitude), tab separated.
pub(crate) fn parse(text: &'static str) -> Option<Schedule> {
    let (mut season, mut fetched) = (None, None);
    let (mut broadcasts, mut countries) = (Vec::new(), Vec::new());
    for line in text.lines() {
        if let Some(header) = line.strip_prefix('#') {
            let header = header.trim();
            if let Some(s) = header.strip_prefix("season ") {
                season = Some(Season::parse(s)?);
            } else if let Some(f) = header.strip_prefix("fetched ") {
                fetched = Some(f);
            }
            continue;
        }
        let f: Vec<&'static str> = line.split('\t').collect();
        match f.as_slice() {
            ["c", code, name] => countries.push((*code, *name)),
            ["b", khz, start, end, days, from, until, country, station, language, target, site, site_country, lat, lon] =>
            {
                let site = if site.is_empty() {
                    None
                } else {
                    Some(Site {
                        name: site,
                        country: site_country,
                        lat: lat.parse().ok()?,
                        lon: lon.parse().ok()?,
                    })
                };
                broadcasts.push(Broadcast {
                    khz: khz.parse().ok()?,
                    start_min: minutes(start)?,
                    end_min: minutes(end)?,
                    days: days_of(days)?,
                    from: day_month(from)?,
                    until: day_month(until)?,
                    country,
                    station,
                    language,
                    target,
                    site,
                });
            }
            [""] => {}
            _ => return None,
        }
    }
    Some(Schedule {
        season: season?,
        fetched: fetched?,
        broadcasts,
        countries,
    })
}

/// `HHMM` to minutes after midnight, `2400` the end of the day.
fn minutes(s: &str) -> Option<u16> {
    if s.len() != 4 {
        return None;
    }
    let (h, m): (u16, u16) = (s[..2].parse().ok()?, s[2..].parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

/// `every`, `irr`, `w<mask>`, `on<DDMM>`.
fn days_of(s: &str) -> Option<Days> {
    match s {
        "every" => Some(Days::Every),
        "irr" => Some(Days::Irregular),
        _ => {
            if let Some(mask) = s.strip_prefix('w') {
                let mask: u8 = mask.parse().ok()?;
                (mask > 0 && mask < 128).then_some(Days::Weekdays(mask))
            } else {
                let (day, month) = day_month(s.strip_prefix("on")?)??;
                Some(Days::On { day, month })
            }
        }
    }
}

/// `DDMM` to (day, month); empty to none. The outer None is a malformed one.
fn day_month(s: &str) -> Option<Option<(u8, u8)>> {
    if s.is_empty() {
        return Some(None);
    }
    if s.len() != 4 {
        return None;
    }
    let (d, m): (u8, u8) = (s[..2].parse().ok()?, s[2..].parse().ok()?);
    ((1..=31).contains(&d) && (1..=12).contains(&m)).then_some(Some((d, m)))
}

/// Whether a broadcast aimed at `target` is aimed at where `lat`, `lon` is.
///
/// The schedule's target areas are words ("Eu - Europe", "C.. - Central
/// .."), not lines; each is drawn here as one or two latitude and longitude
/// boxes, generous at the edges, so "aimed at you" errs towards yes near a
/// border and never says yes across a continent. A target that is a country's
/// ITU code names no box here, and an unknown code is never aimed.
pub fn aims_at(target: &str, lat: f64, lon: f64) -> bool {
    if target == "Glo" {
        return true;
    }
    AREAS
        .iter()
        .find(|(code, _)| *code == target)
        .is_some_and(|(_, boxes)| {
            boxes.iter().any(|&(s, n, w, e)| {
                (s..=n).contains(&lat)
                    && if w <= e {
                        (w..=e).contains(&lon)
                    } else {
                        lon >= w || lon <= e
                    }
            })
        })
}

/// The README's table III, the areas by their codes, each in the README's
/// words up to its parenthesis (`Am` is "America(s)" there).
const TARGETS: &[(&str, &str)] = &[
    ("Af", "Africa"),
    ("Am", "America"),
    ("As", "Asia"),
    ("Car", "Caribbean, Gulf of Mexico, Florida Waters"),
    ("Cau", "Caucasus"),
    ("CIS", "Commonwealth of Independent States"),
    ("CNA", "Central North America"),
    ("ENA", "Eastern North America"),
    ("ENE", "East-northeast"),
    ("ESE", "East-southeast"),
    ("Eu", "Europe"),
    ("FE", "Far East"),
    ("Glo", "Global"),
    ("In", "Indian subcontinent"),
    ("LAm", "Latin America"),
    ("ME", "Middle East"),
    ("NAO", "North Atlantic Ocean"),
    ("NE", "Northeast"),
    ("NNE", "North-northeast"),
    ("NNW", "North-northwest"),
    ("NW", "Northwest"),
    ("Oc", "Oceania"),
    ("SAO", "South Atlantic Ocean"),
    ("SE", "Southeast"),
    ("SEA", "South East Asia"),
    ("SEE", "South East Europe"),
    ("Sib", "Siberia"),
    ("SSE", "South-southeast"),
    ("SSW", "South-southwest"),
    ("SW", "Southwest"),
    ("Tib", "Tibet"),
    ("WIO", "Western Indian Ocean"),
    ("WNA", "Western North America"),
    ("WNW", "West-northwest"),
    ("WSW", "West-southwest"),
];

/// The README's compass prefixes on an area's code.
const PREFIXES: &[(&str, &str)] = &[
    ("C", "Central"),
    ("E", "East"),
    ("N", "North"),
    ("S", "South"),
    ("W", "West"),
];

/// A box: south, north, west, east, in degrees; west over east crosses 180.
type Area = (f64, f64, f64, f64);

/// The README's target areas (table III), with the compass prefixes the
/// schedule uses on them.
const AREAS: &[(&str, &[Area])] = &[
    ("Eu", &[(34.0, 72.0, -25.0, 45.0)]),
    ("WEu", &[(35.0, 62.0, -11.0, 8.0)]),
    ("CEu", &[(45.0, 56.0, 5.0, 25.0)]),
    ("EEu", &[(44.0, 70.0, 20.0, 45.0)]),
    ("NEu", &[(54.0, 72.0, -25.0, 32.0)]),
    ("SEu", &[(34.0, 47.0, -10.0, 30.0)]),
    ("SEE", &[(34.0, 48.0, 13.0, 30.0)]),
    ("Cau", &[(38.0, 45.0, 37.0, 50.0)]),
    (
        "CIS",
        &[(35.0, 78.0, 20.0, 180.0), (60.0, 72.0, -180.0, -168.0)],
    ),
    (
        "Sib",
        &[(48.0, 78.0, 60.0, 180.0), (60.0, 72.0, -180.0, -168.0)],
    ),
    ("ME", &[(12.0, 42.0, 25.0, 63.0)]),
    ("Af", &[(-35.0, 38.0, -18.0, 52.0)]),
    ("NAf", &[(18.0, 38.0, -18.0, 35.0)]),
    ("WAf", &[(0.0, 28.0, -18.0, 16.0)]),
    ("CAf", &[(-12.0, 12.0, 8.0, 32.0)]),
    ("EAf", &[(-12.0, 18.0, 28.0, 52.0)]),
    ("SAf", &[(-35.0, -8.0, 10.0, 42.0)]),
    ("As", &[(-11.0, 78.0, 25.0, 180.0)]),
    ("CAs", &[(35.0, 56.0, 46.0, 88.0)]),
    ("SAs", &[(5.0, 38.0, 60.0, 98.0)]),
    ("In", &[(5.0, 36.0, 60.0, 98.0)]),
    ("NIn", &[(20.0, 36.0, 68.0, 90.0)]),
    ("SIn", &[(5.0, 20.0, 72.0, 88.0)]),
    ("Tib", &[(27.0, 37.0, 78.0, 100.0)]),
    ("FE", &[(18.0, 60.0, 100.0, 150.0)]),
    ("SEA", &[(-11.0, 25.0, 92.0, 141.0)]),
    (
        "Oc",
        &[(-50.0, 0.0, 110.0, 180.0), (-50.0, 0.0, -180.0, -130.0)],
    ),
    ("Am", &[(-56.0, 72.0, -170.0, -34.0)]),
    ("NAm", &[(15.0, 72.0, -170.0, -50.0)]),
    ("ENA", &[(24.0, 50.0, -90.0, -52.0)]),
    ("CNA", &[(25.0, 50.0, -105.0, -88.0)]),
    ("WNA", &[(30.0, 62.0, -130.0, -105.0)]),
    ("CAm", &[(7.0, 23.0, -93.0, -77.0)]),
    ("Car", &[(10.0, 30.0, -98.0, -59.0)]),
    ("LAm", &[(-56.0, 32.0, -118.0, -34.0)]),
    ("SAm", &[(-56.0, 13.0, -82.0, -34.0)]),
    ("NAO", &[(30.0, 70.0, -60.0, 0.0)]),
];

#[cfg(test)]
mod tests {
    use super::season::utc;
    use super::*;

    const FIXTURE: &str = "# EiBi, as monas's sked reads it\n\
# season B26\n\
# fetched 2026-12-05\n\
c\tROU\tRomania\n\
c\tCHN\tChina\n\
b\t7205\t1900\t2100\tevery\t\t\tROU\tRadio Romania Int.\tRomanian\tSEu\tGalbeni\tROU\t46.75\t26.69\n\
b\t7205\t1800\t2000\tw31\t\t\tCHN\tChina Radio Int.\tChinese\tEu\t\t\t\t\n\
b\t9500\t2300\t0100\tevery\t\t\tROU\tRadio Romania Int.\tEnglish\tENA\tTiganesti\tROU\t44.75\t26.1\n\
b\t9600.5\t0000\t2400\tirr\t\t\tCHN\tSome Station\t\tCHN\t\t\t\t\n\
b\t11700\t1000\t1100\ton2912\t\t\tCHN\tA Special\tEnglish\tEu\t\t\t\t\n\
b\t11800\t1000\t1100\tevery\t0112\t3112\tCHN\tDecember Only\tEnglish\tEu\t\t\t\t\n";

    fn fixture() -> Schedule {
        parse(FIXTURE).expect("the fixture parses")
    }

    #[test]
    fn a_line_parses_with_its_site() {
        let s = fixture();
        assert_eq!(s.season.to_string(), "B26");
        assert_eq!(s.fetched, "2026-12-05");
        assert_eq!(s.broadcasts.len(), 6);
        let rri = &s.broadcasts[0];
        assert_eq!(rri.khz, 7205.0);
        assert_eq!((rri.start_min, rri.end_min), (19 * 60, 21 * 60));
        assert_eq!(rri.station, "Radio Romania Int.");
        assert_eq!(rri.language, "Romanian");
        assert_eq!(rri.target, "SEu");
        assert_eq!(
            rri.site,
            Some(Site {
                name: "Galbeni",
                country: "ROU",
                lat: 46.75,
                lon: 26.69
            })
        );
        assert_eq!(s.broadcasts[1].site, None);
        assert_eq!(s.broadcasts[1].days, Days::Weekdays(31));
        assert_eq!(s.broadcasts[3].khz, 9600.5);
        assert_eq!(s.broadcasts[3].days, Days::Irregular);
        assert_eq!(s.broadcasts[3].language, "");
        assert_eq!(s.broadcasts[4].days, Days::On { day: 29, month: 12 });
        assert_eq!(s.broadcasts[5].from, Some((1, 12)));
        assert_eq!(s.broadcasts[5].until, Some((31, 12)));
        assert_eq!(s.country("ROU"), Some("Romania"));
        assert_eq!(s.country("XYZ"), None);
    }

    #[test]
    fn a_broken_snapshot_is_refused() {
        assert!(parse("b\t7205\n").is_none());
        assert!(parse(
            "# season B26\n# fetched 2026-12-05\nb\tx\t1900\t2100\tevery\t\t\tR\tS\tL\tT\t\t\t\t\n"
        )
        .is_none());
        assert!(parse("# fetched 2026-12-05\n").is_none(), "no season");
    }

    #[test]
    fn on_air_at_a_time() {
        let s = fixture();
        // Wednesday 9 December 2026.
        let names = |t| -> Vec<&str> {
            s.on_air(7200.0, 7450.0, t)
                .iter()
                .map(|b| b.station)
                .collect()
        };
        assert_eq!(
            names(utc(2026, 12, 9, 19)),
            ["Radio Romania Int.", "China Radio Int."]
        );
        assert_eq!(names(utc(2026, 12, 9, 21)), Vec::<&str>::new());
        // Saturday: CRI's Monday to Friday is off.
        assert_eq!(names(utc(2026, 12, 12, 19)), ["Radio Romania Int."]);
    }

    #[test]
    fn a_broadcast_over_midnight_belongs_to_the_day_it_began() {
        let s = fixture();
        let late = &s.broadcasts[2];
        assert!(late.on_air(utc(2026, 12, 9, 23)));
        assert!(late.on_air(utc(2026, 12, 10, 0)));
        assert!(!late.on_air(utc(2026, 12, 10, 1)));
        assert!(!late.on_air(utc(2026, 12, 10, 22)));
    }

    #[test]
    fn dates_and_parts_of_the_season() {
        let s = fixture();
        let (special, december) = (&s.broadcasts[4], &s.broadcasts[5]);
        assert!(special.on_air(utc(2026, 12, 29, 10)));
        assert!(!special.on_air(utc(2026, 12, 28, 10)));
        assert!(december.on_air(utc(2026, 12, 15, 10)));
        assert!(!december.on_air(utc(2027, 1, 2, 10)));
        assert!(
            s.broadcasts[3].on_air(utc(2026, 12, 9, 3)),
            "irregular counts as on"
        );
    }

    #[test]
    fn aims_at_reads_the_areas() {
        let vienna = (48.21, 16.37);
        assert!(aims_at("Eu", vienna.0, vienna.1));
        assert!(aims_at("CEu", vienna.0, vienna.1));
        assert!(
            !aims_at("SEu", 52.52, 13.4),
            "Berlin is not southern Europe"
        );
        assert!(aims_at("Glo", -45.0, 170.0));
        assert!(aims_at("ENA", 40.71, -74.01));
        assert!(!aims_at("WNA", 40.71, -74.01));
        assert!(aims_at("FE", 35.68, 139.69));
        assert!(!aims_at("XYZ", vienna.0, vienna.1));
        assert!(
            !aims_at("AUT", vienna.0, vienna.1),
            "a country code names no box"
        );
    }

    #[test]
    fn the_snapshot_parses_whole() {
        let s = schedule();
        assert_eq!(s.season.to_string(), "B26");
        assert!(s.broadcasts.len() > 3500, "{}", s.broadcasts.len());
        assert!(s.broadcasts.iter().filter(|b| b.site.is_some()).count() > 3000);
        assert!(s
            .broadcasts
            .iter()
            .all(|b| crate::signal::listen::bands::shortwave().any(|band| {
                crate::signal::listen::bands::pieces(band)
                    .iter()
                    .any(|p| (p.lo_khz as f32..=p.hi_khz as f32).contains(&b.khz))
            })));
    }

    #[test]
    fn a_target_is_named_as_the_readme_names_it() {
        let s = fixture();
        assert_eq!(s.target("Eu").as_deref(), Some("Europe"));
        assert_eq!(s.target("SEu").as_deref(), Some("South Europe"));
        assert_eq!(s.target("NAm").as_deref(), Some("North America"));
        assert_eq!(s.target("SEA").as_deref(), Some("South East Asia"));
        assert_eq!(s.target("Glo").as_deref(), Some("Global"));
        assert_eq!(s.target("ROU").as_deref(), Some("Romania"));
        assert_eq!(s.target("XQZ"), None);
        assert_eq!(s.target("Q"), None);
    }
}
