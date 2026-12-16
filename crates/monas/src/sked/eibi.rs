// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The generator of `eibi.tsv`: Eike Bierwirth's schedule (`sked-<season>.csv`)
//! and the code tables of its README, read as EiBi writes them, filtered to
//! the broadcasts in the shortwave broadcasting bands, and resolved to
//! language names, country names and transmitter sites with their places.
//! Test code only: `packaging/update-eibi.sh` runs it.

use std::collections::HashMap;

use super::{Days, Season};

/// A file as EiBi writes it, ISO 8859-1, to text.
pub(super) fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// A transmitter site in the README's table IV.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SiteRow {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// The README's code tables.
#[derive(Debug, Default)]
pub(super) struct Readme {
    pub languages: HashMap<String, String>,
    pub countries: Vec<(String, String)>,
    /// By country, each site with its code (None for the main site, written
    /// without one).
    pub sites: HashMap<String, Vec<(Option<String>, SiteRow)>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    None,
    Languages,
    Countries,
    Sites,
}

/// A table row: three spaces, a code, two spaces or more, the rest.
fn table_row(line: &str) -> Option<(&str, &str)> {
    let body = line.strip_prefix("   ")?;
    if body.starts_with(' ') {
        return None;
    }
    let end = body.find(' ')?;
    let (code, rest) = body.split_at(end);
    rest.starts_with("  ").then(|| (code, rest.trim()))
}

pub(super) fn parse_readme(text: &str) -> Readme {
    let mut r = Readme::default();
    let mut section = Section::None;
    let mut country: Option<String> = None;
    for line in text.lines() {
        match line.trim() {
            "I) Language codes." => section = Section::Languages,
            "II) Country codes." => section = Section::Countries,
            "III) Target-area codes." => section = Section::None,
            "IV) Transmitter site codes." => section = Section::Sites,
            _ => {}
        }
        match section {
            Section::None => {}
            Section::Languages => {
                if let Some((code, rest)) = table_row(line) {
                    let name = rest.split([':', '(', '[']).next().unwrap_or("").trim();
                    if !name.is_empty() {
                        r.languages.insert(code.to_string(), name.to_string());
                    }
                }
            }
            Section::Countries => {
                if let Some((code, rest)) = table_row(line) {
                    if is_code(code) {
                        let name = rest.trim_end_matches('*').trim();
                        r.countries.push((code.to_string(), name.to_string()));
                    }
                }
            }
            Section::Sites => {
                let body = if let Some((code, body)) = line
                    .strip_prefix("   ")
                    .and_then(|l| l.split_once(": "))
                    .filter(|(code, _)| is_code(code))
                {
                    country = Some(code.to_string());
                    body
                } else if line.starts_with("        ") && !line.trim().is_empty() {
                    line.trim()
                } else {
                    if !line.trim().is_empty() {
                        country = None;
                    }
                    continue;
                };
                let (Some(c), Some((at, (lat, lon)))) = (&country, find_place(body)) else {
                    continue;
                };
                let (code, name) = match site_code(body) {
                    Some(code) => (Some(code.to_string()), &body[code.len() + 1..at]),
                    None => (None, &body[..at]),
                };
                let name = name.trim().trim_end_matches([',', ':']).trim().to_string();
                r.sites
                    .entry(c.clone())
                    .or_default()
                    .push((code, SiteRow { name, lat, lon }));
            }
        }
    }
    r
}

/// An ITU country code as EiBi writes them: one to three capitals or digits.
fn is_code(s: &str) -> bool {
    (1..=3).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// A site's own code: one to three letters or digits and a hyphen, at the
/// start of its line.
fn site_code(body: &str) -> Option<&str> {
    let (code, rest) = body.split_once('-')?;
    ((1..=3).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_alphanumeric())
        && rest.starts_with(|c: char| !c.is_whitespace()))
    .then_some(code)
}

/// `34N32-69E20`, `26S07'40"-28E12'20"`: the last such place in `s`.
pub(super) fn parse_place(s: &str) -> Option<(f64, f64)> {
    find_place(s).map(|(_, p)| p)
}

/// The last place in `s`, and the byte it starts at.
fn find_place(s: &str) -> Option<(usize, (f64, f64))> {
    let b = s.as_bytes();
    (0..b.len())
        .rev()
        .filter(|&i| i == 0 || !b[i - 1].is_ascii_digit())
        .find_map(|i| place_at(b, i).map(|p| (i, p)))
}

/// Degrees (`max` digits at most), a hemisphere letter, two digits of
/// minutes and optionally `'SS"`; the signed degrees and where it ended.
fn angle(b: &[u8], mut i: usize, max: usize, hemis: [u8; 2]) -> Option<(f64, usize)> {
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() && i - start < max {
        i += 1;
    }
    if i == start {
        return None;
    }
    let deg: f64 = std::str::from_utf8(&b[start..i]).ok()?.parse().ok()?;
    let sign = match b.get(i)? {
        h if *h == hemis[0] => 1.0,
        h if *h == hemis[1] => -1.0,
        _ => return None,
    };
    let two = |at: usize| -> Option<f64> {
        let d = b.get(at..at + 2)?;
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| f64::from((d[0] - b'0') * 10 + (d[1] - b'0')))
    };
    let min = two(i + 1)?;
    i += 3;
    let mut sec = 0.0;
    if b.get(i) == Some(&b'\'') && b.get(i + 3) == Some(&b'"') {
        sec = two(i + 1)?;
        i += 4;
    }
    Some((sign * (deg + min / 60.0 + sec / 3600.0), i))
}

fn place_at(b: &[u8], i: usize) -> Option<(f64, f64)> {
    let (lat, i) = angle(b, i, 2, *b"NS")?;
    if b.get(i) != Some(&b'-') {
        return None;
    }
    let (lon, _) = angle(b, i + 1, 3, *b"EW")?;
    Some((lat, lon))
}

const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Lines that are not a broadcast heard as scheduled: an alternative
/// frequency not usually in use, a harmonic, an intermodulation product, a
/// spurious signal, a sideband transmission.
const NOT_BROADCASTS: [&str; 6] = ["alt", "harm", "imod", "spur", "LSB", "USB"];

/// Entry #3 of a line: the days, or None for a line that is not a broadcast
/// to keep (an alternative frequency, a harmonic, a sideband).
pub(super) fn parse_days(s: &str) -> Option<Days> {
    if s.is_empty() {
        return Some(Days::Every);
    }
    if NOT_BROADCASTS.contains(&s) {
        return None;
    }
    if s.bytes().all(|b| (b'1'..=b'7').contains(&b)) {
        let mask = s.bytes().fold(0u8, |m, b| m | 1 << (b - b'1'));
        return Some(Days::Weekdays(mask));
    }
    if let Some(on) = date(s) {
        return Some(on);
    }
    Some(weekdays(s).map_or(Days::Irregular, Days::Weekdays))
}

/// `29Oct`, `3Nov`.
fn date(s: &str) -> Option<Days> {
    let split = s.find(|c: char| !c.is_ascii_digit())?;
    let (d, m) = s.split_at(split);
    let day: u8 = d.parse().ok().filter(|d| (1..=31).contains(d))?;
    let month = MONTHS.iter().position(|&n| n == m)? as u8 + 1;
    Some(Days::On { day, month })
}

/// `Mo-Fr`, `We-Mo`, `SaSu`, `Tu,Th`: the mask, bit 0 Monday.
fn weekdays(s: &str) -> Option<u8> {
    let day = |d: &str| WEEKDAYS.iter().position(|&w| w == d);
    let mut mask = 0u8;
    for part in s.split(',') {
        if let Some((a, b)) = part.split_once('-') {
            let (mut a, b) = (day(a)?, day(b)?);
            loop {
                mask |= 1 << a;
                if a == b {
                    break;
                }
                a = (a + 1) % 7;
            }
        } else {
            if part.is_empty() || part.len() % 2 != 0 || !part.is_ascii() {
                return None;
            }
            for k in (0..part.len()).step_by(2) {
                mask |= 1 << day(&part[k..k + 2])?;
            }
        }
    }
    Some(mask)
}

/// The site a line's entry #8 names, for a station of `home`.
pub(super) fn site<'r>(readme: &'r Readme, home: &str, remarks: &str) -> Option<&'r SiteRow> {
    let (country, code) = if remarks.is_empty() {
        (home, None)
    } else if let Some(host) = remarks.strip_prefix('/') {
        match host.split_once('-') {
            Some((c, k)) => (c, Some(k)),
            None => (host, None),
        }
    } else {
        (home, Some(remarks))
    };
    if !is_code(country) {
        return None;
    }
    let sites = readme.sites.get(country)?;
    let found = match code {
        Some(k) => sites.iter().find(|(c, _)| c.as_deref() == Some(k)),
        None => sites
            .iter()
            .find(|(c, _)| c.is_none())
            .or_else(|| (sites.len() == 1).then(|| &sites[0])),
    };
    found.map(|(_, s)| s)
}

/// Whether `khz` is in a shortwave broadcasting band, in any Region.
fn in_a_band(khz: f32) -> bool {
    use crate::signal::listen::bands::{pieces, shortwave};
    shortwave().any(|b| {
        pieces(b)
            .iter()
            .any(|p| (p.lo_khz as f32..=p.hi_khz as f32).contains(&khz))
    })
}

/// No tab or line break inside a field of the snapshot.
fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_string()
}

/// One line of the csv to one row of the snapshot, or None when it is left
/// out.
pub(super) fn row(line: &str, readme: &Readme, season: Season) -> Option<String> {
    let f: Vec<&str> = line.trim_end_matches(['\r', '\n']).split(';').collect();
    let [khz, time, days, home, station, language, target, remarks, persistence, start, stop] =
        f.as_slice()
    else {
        return None;
    };
    let freq: f32 = khz.trim().parse().ok()?;
    if !in_a_band(freq) {
        return None;
    }
    let (on, off) = time.split_once('-')?;
    super::minutes(on)?;
    super::minutes(off)?;
    let p: u32 = if persistence.is_empty() {
        0
    } else {
        persistence.parse().ok()?
    };
    let off_season = (p == 5 && !season.summer) || (p == 4 && season.summer);
    if p >= 90 || p == 8 || off_season {
        return None;
    }
    if language.starts_with('-') && *language != "-MX" {
        return None;
    }
    if station.to_ascii_lowercase().contains("jammer") {
        return None;
    }
    let days = match parse_days(days)? {
        Days::Every => "every".to_string(),
        Days::Irregular => "irr".to_string(),
        Days::Weekdays(m) => format!("w{m}"),
        Days::On { day, month } => format!("on{day:02}{month:02}"),
    };
    // Dates count only on a line valid for part of the season (#9 = 6); on
    // others they are for information.
    let window = |s: &str| -> String {
        if p == 6 && super::day_month(s).flatten().is_some() {
            s.to_string()
        } else {
            String::new()
        }
    };
    // A line in two languages names both, `E,R`; a code the README does not
    // list stays as written.
    let language = language
        .split(',')
        .map(|code| readme.languages.get(code).map_or(code, String::as_str))
        .collect::<Vec<_>>()
        .join(" / ");
    let site_country = match remarks.strip_prefix('/') {
        Some(host) => host.split('-').next().unwrap_or(home),
        None => home,
    };
    let (site_name, site_country, lat, lon) = match site(readme, home, remarks) {
        Some(s) => (
            clean(&s.name),
            site_country.to_string(),
            format!("{:.6}", s.lat),
            format!("{:.6}", s.lon),
        ),
        None => Default::default(),
    };
    Some(
        [
            "b".to_string(),
            khz.trim().to_string(),
            on.to_string(),
            off.to_string(),
            days,
            window(start),
            window(stop),
            clean(home),
            clean(station),
            clean(&language),
            clean(target),
            site_name,
            site_country,
            lat,
            lon,
        ]
        .join("\t"),
    )
}

/// The whole snapshot.
pub(super) fn snapshot(
    csv: &str,
    readme: &Readme,
    season: Season,
    fetched: &str,
    sums: &str,
) -> String {
    let mut out = vec![
        "# The EiBi shortwave schedule (Eike Bierwirth, eibispace.de), as".to_string(),
        "# monas's sked reads it. Generated by packaging/update-eibi.sh; do not".to_string(),
        "# edit by hand. EiBi's terms: free of cost, free to download, use, copy".to_string(),
        "# and distribute, and to use within third-party software.".to_string(),
        format!("# season {season}"),
        format!("# fetched {fetched}"),
    ];
    out.extend(
        sums.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| format!("# sha256 {}", l.trim())),
    );
    out.extend(
        readme
            .countries
            .iter()
            .map(|(c, n)| format!("c\t{}\t{}", clean(c), clean(n))),
    );
    out.extend(csv.lines().filter_map(|l| row(l, readme, season)));
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    const README: &str = "\
D) Codes used.
   I) Language codes.
   
   Numbers are number of speakers. 4m = 4 millions.
   -CW   Morse Station
   A     Arabic (300m)                                                       [arb]
   AB    Abkhaz: Georgia-Abkhazia (0.1m)                                     [abk]
   E     English (1500m)                                                     [eng]
   R     Russian (260m)                                                      [rus]
   RO    Romanian: Romania (24m), Moldova (3m)                               [ron]
         Zomi-Chin: see Chin-Zomi (C-Z)

   II) Country codes.
   Countries are referred to by their ITU code
   Asterisks (*) denote non-official abbreviations
   
   AFS  South Africa
   BUL  Bulgaria
   CAB  Cabinda *
   ROU  Romania
   TWN  Taiwan

   III) Target-area codes.
   Af  - Africa

   IV) Transmitter site codes.
   One-letter or two-letter codes for different transmitter sites within one country.
    
   AFS: Meyerton 26S35-28E08 except:
        ct-Cape Town 33S41-18E42
        j-Johannesburg 26S07'40\"-28E12'20\"
   BUL: s-Sofia-Kostinbrod 42N49-23E13
   ROU: g-Galbeni 46N45-26E41
        s-Saftica 44N38-27E05
        t-Tiganesti 44N45-26E06
   TWN: f-Fangliao FAN 22N23-120E34
        h-Huwei (Yunlin province) 23N43-120E25
   XXX: xx-Unknown site
";

    fn readme() -> Readme {
        parse_readme(README)
    }

    const B26: Season = Season {
        summer: false,
        year: 2026,
    };

    #[test]
    fn latin1_is_read_byte_for_character() {
        assert_eq!(latin1(b"Caf\xe9 B\xfcschel"), "Café Büschel");
    }

    #[test]
    fn the_readme_tables_read() {
        let r = readme();
        assert_eq!(r.languages.get("RO").map(String::as_str), Some("Romanian"));
        assert_eq!(r.languages.get("AB").map(String::as_str), Some("Abkhaz"));
        assert_eq!(r.languages.get("A").map(String::as_str), Some("Arabic"));
        assert_eq!(
            r.languages.get("-CW").map(String::as_str),
            Some("Morse Station")
        );
        assert_eq!(r.languages.len(), 6);
        assert_eq!(
            r.countries,
            [
                ("AFS".to_string(), "South Africa".to_string()),
                ("BUL".to_string(), "Bulgaria".to_string()),
                ("CAB".to_string(), "Cabinda".to_string()),
                ("ROU".to_string(), "Romania".to_string()),
                ("TWN".to_string(), "Taiwan".to_string()),
            ]
        );
        assert_eq!(r.sites["ROU"].len(), 3);
        assert_eq!(r.sites["AFS"][0].0, None);
        assert_eq!(r.sites["AFS"][0].1.name, "Meyerton");
        assert_eq!(r.sites["TWN"][1].1.name, "Huwei (Yunlin province)");
        assert!(
            !r.sites.contains_key("XXX"),
            "a site with no place is no site"
        );
    }

    #[test]
    fn places_read_in_both_forms() {
        let near = |a: Option<(f64, f64)>, b: (f64, f64)| {
            let a = a.expect("a place");
            assert!(
                (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
                "{a:?} {b:?}"
            );
        };
        near(
            parse_place("k-Kabul 34N32-69E20"),
            (34.0 + 32.0 / 60.0, 69.0 + 20.0 / 60.0),
        );
        near(
            parse_place("j-Johannesburg 26S07'40\"-28E12'20\""),
            (
                -(26.0 + 7.0 / 60.0 + 40.0 / 3600.0),
                28.0 + 12.0 / 60.0 + 20.0 / 3600.0,
            ),
        );
        near(
            parse_place("Ascension Island, 07S54-14W23"),
            (-7.9, -(14.0 + 23.0 / 60.0)),
        );
        near(
            parse_place("Barranquilla 10N55-074W46"),
            (10.0 + 55.0 / 60.0, -(74.0 + 46.0 / 60.0)),
        );
        assert_eq!(parse_place("xx-Unknown site"), None);
        assert_eq!(parse_place("Halls Creek NSW, 50 km NE of Tamsworth"), None);
    }

    #[test]
    fn days_read_as_eibi_writes_them() {
        assert_eq!(parse_days(""), Some(Days::Every));
        assert_eq!(parse_days("Mo-Fr"), Some(Days::Weekdays(0b001_1111)));
        assert_eq!(parse_days("We-Mo"), Some(Days::Weekdays(0b111_1101)));
        assert_eq!(parse_days("SaSu"), Some(Days::Weekdays(0b110_0000)));
        assert_eq!(parse_days("Tu,Th"), Some(Days::Weekdays(0b000_1010)));
        assert_eq!(parse_days("Sa"), Some(Days::Weekdays(0b010_0000)));
        assert_eq!(parse_days("1245"), Some(Days::Weekdays(0b001_1011)));
        assert_eq!(parse_days("29Oct"), Some(Days::On { day: 29, month: 10 }));
        assert_eq!(parse_days("3Nov"), Some(Days::On { day: 3, month: 11 }));
        for irregular in [
            "irr", "1.Sa", "Last7", "tent", "test", "Ram", "MF-15", "altFr", "1WeFr",
        ] {
            assert_eq!(parse_days(irregular), Some(Days::Irregular), "{irregular}");
        }
        for out in ["alt", "harm", "imod", "spur", "LSB", "USB"] {
            assert_eq!(parse_days(out), None, "{out}");
        }
    }

    #[test]
    fn a_site_is_found_as_the_readme_says() {
        let r = readme();
        let name = |home: &str, rem: &str| site(&r, home, rem).map(|s| s.name.clone());
        assert_eq!(name("ROU", "g").as_deref(), Some("Galbeni"));
        assert_eq!(name("D", "/BUL-s").as_deref(), Some("Sofia-Kostinbrod"));
        assert_eq!(
            name("AFS", "").as_deref(),
            Some("Meyerton"),
            "the main site"
        );
        assert_eq!(name("USA", "/AFS").as_deref(), Some("Meyerton"));
        assert_eq!(
            name("BUL", "").as_deref(),
            Some("Sofia-Kostinbrod"),
            "the only site"
        );
        assert_eq!(name("TWN", ""), None, "no main site: unknown");
        assert_eq!(name("ROU", "zz"), None);
        assert_eq!(name("ROU", "Jammer site?"), None);
    }

    #[test]
    fn a_line_becomes_a_row_with_its_site_and_language() {
        let r = readme();
        assert_eq!(
            row("7205;1900-2100;;ROU;Radio Romania Int.;RO;SEu;g;0;;", &r, B26).as_deref(),
            Some("b\t7205\t1900\t2100\tevery\t\t\tROU\tRadio Romania Int.\tRomanian\tSEu\tGalbeni\tROU\t46.750000\t26.683333")
        );
        assert_eq!(
            row(
                "9600.5;2300-0100;Mo-Fr;TWN;Radio Taiwan Int.;XX;Eu;;1;;",
                &r,
                B26
            )
            .as_deref(),
            Some("b\t9600.5\t2300\t0100\tw31\t\t\tTWN\tRadio Taiwan Int.\tXX\tEu\t\t\t\t")
        );
        let both = row("7205;1900-2100;;ROU;Two Languages;E,R;Eu;g;0;;", &r, B26).unwrap();
        assert_eq!(both.split('\t').nth(9), Some("English / Russian"));
        assert_eq!(
            row("11800;1000-1100;;ROU;Season Part;E;Eu;t;6;0112;3112", &r, B26).as_deref(),
            Some("b\t11800\t1000\t1100\tevery\t0112\t3112\tROU\tSeason Part\tEnglish\tEu\tTiganesti\tROU\t44.750000\t26.100000")
        );
    }

    #[test]
    fn utility_jammers_and_the_off_season_are_left_out() {
        let r = readme();
        for (why, line) in [
            (
                "outside the bands",
                "7500;1900-2100;;ROU;Out of Band;RO;Eu;g;0;;",
            ),
            ("medium wave", "1566;1100-1230;;ROU;MW;RO;Eu;g;0;;"),
            ("inactive", "7205;1900-2100;;ROU;Gone;RO;Eu;g;8;;"),
            ("utility", "7205;1900-2100;;ROU;Navy;;Eu;g;91;;"),
            ("summer only", "7205;1900-2100;;ROU;Summer;RO;Eu;g;5;;"),
            ("teletype", "7205;1900-2100;;ROU;Data;-TY;Eu;g;1;;"),
            ("a jammer", "7205;1900-2100;;CHN;Chinese Jammer;M;FE;;1;;"),
            (
                "an alternative frequency",
                "7205;1900-2100;alt;ROU;Alt;RO;Eu;g;1;;",
            ),
            ("ten fields", "7205;1900-2100;;ROU;Short;RO;Eu;g;1;"),
            ("a bad time", "7205;19-21;;ROU;Bad;RO;Eu;g;1;;"),
        ] {
            assert_eq!(row(line, &r, B26), None, "{why}");
        }
        let a26 = Season {
            summer: true,
            year: 2026,
        };
        assert!(row("7205;1900-2100;;ROU;Summer;RO;Eu;g;5;;", &r, a26).is_some());
        assert!(row("7205;1900-2100;;ROU;Winter;RO;Eu;g;4;;", &r, a26).is_none());
        assert!(
            row("7205;1900-2100;;ROU;Music;-MX;Eu;g;1;;", &r, B26).is_some(),
            "music is broadcasting"
        );
    }

    #[test]
    fn the_snapshot_is_what_the_schedule_reads() {
        let r = readme();
        let csv = "kHz:75;Time(UTC):93;Days:59;ITU:49;Station:201;Lng:49;Target:62;Remarks:135;P:35;Start:60;Stop:60;\n\
                   7205;1900-2100;;ROU;Radio Romania Int.;RO;SEu;g;0;;\n\
                   7500;1900-2100;;ROU;Out of Band;RO;Eu;g;0;;\n";
        let text = snapshot(
            csv,
            &r,
            B26,
            "2026-12-05",
            "abc  sked-B26.csv\ndef  README.TXT\n",
        );
        let leaked: &'static str = Box::leak(text.into_boxed_str());
        let s = super::super::parse(leaked).expect("the schedule reads what the generator writes");
        assert_eq!(s.season, B26);
        assert_eq!(s.fetched, "2026-12-05");
        assert_eq!(s.broadcasts.len(), 1);
        assert_eq!(s.country("ROU"), Some("Romania"));
        assert!(leaked.contains("# sha256 abc  sked-B26.csv"));
    }

    /// Writes `eibi.tsv` from what `packaging/update-eibi.sh` downloaded into
    /// `SDRTOP_EIBI_DIR`: `sked-<season>.csv`, `README.TXT`, `SEASON`,
    /// `FETCHED` and `SHA256SUMS`.
    #[test]
    #[ignore = "regenerates the snapshot; run through packaging/update-eibi.sh"]
    fn regenerate_the_eibi_snapshot() {
        let dir = std::path::PathBuf::from(
            std::env::var("SDRTOP_EIBI_DIR").expect("SDRTOP_EIBI_DIR names the download"),
        );
        let bytes = |f: &str| std::fs::read(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        let text = |f: &str| latin1(&bytes(f));
        let season_name = text("SEASON").trim().to_string();
        let season = Season::parse(&season_name).expect("SEASON is A26, B26, ...");
        let readme = parse_readme(&text("README.TXT"));
        let out = snapshot(
            &text(&format!("sked-{season_name}.csv")),
            &readme,
            season,
            text("FETCHED").trim(),
            &text("SHA256SUMS"),
        );
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/sked/eibi.tsv");
        std::fs::write(file, out).unwrap();
    }
}
