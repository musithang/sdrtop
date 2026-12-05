// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Which ITU Region a place is in, and whether it is in the Tropical Zone:
//! what decides which shortwave bands are allocated to broadcasting where the
//! listener is.
//!
//! The Radio Regulations, Article 5, Section I (as 47 CFR 2.104 reproduces
//! it) draw the Regions with three lines, then move whole countries:
//!
//! - **Line A**: from the North Pole along 40° E to 40° N; by great-circle
//!   arc to 60° E on the Tropic of Cancer; along 60° E to the South Pole.
//! - **Line B**: from the North Pole along 10° W to 72° N; by great-circle
//!   arcs to 50° W 40° N and to 20° W 10° S; along 20° W to the South Pole.
//! - **Line C**: from the North Pole by great-circle arc to 65°30′ N on the
//!   international boundary in the Bering Strait (168°58′37″ W, the 1867
//!   convention line); by arcs to 165° E 50° N and to 170° W 10° N; along
//!   10° N to 120° W; along 120° W to the South Pole.
//!
//! Region 1 lies between B and A, Region 2 between C and B, Region 3 between
//! A and C. Region 1 also takes the whole of Armenia, Azerbaijan, the Russian
//! Federation, Georgia, Kazakhstan, Mongolia, Uzbekistan, Kyrgyzstan,
//! Tajikistan, Turkmenistan, Turkey and Ukraine, and the area north of the
//! Russian Federation between lines A and C; Iran, all of it, is Region 3.
//!
//! The Tropical Zone is, in Region 2, between the Tropics; in Regions 1 and
//! 3, between 30° N and 35° S, with the area between 40° E and 80° E from
//! 30° N to 40° N and the part of Libya north of 30° N. (Region 2 may extend
//! it to 33° N by special agreement between the countries concerned; that is
//! an agreement, not a line, and is not drawn here.)
//!
//! **The countries are Natural Earth's**, the admin-0 outlines at 1:50m
//! (public domain, naturalearthdata.com), only the fourteen the Regulations
//! name, embedded as `itu_countries.geojson` and generated, never typed
//! (POLICY.md, rule 7): `regenerate_the_itu_countries` writes it from the
//! full file. At that scale a border is good to a few kilometres, so
//! a place that close to one of these borders may be put on the wrong side.

use std::sync::OnceLock;

use serde::Serialize;

/// One of the three Regions the Radio Regulations divide the world into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Region {
    /// Europe, Africa, the Middle East west of line A, the former Soviet Union.
    One,
    /// The Americas and Greenland.
    Two,
    /// Asia east of line A, Oceania.
    Three,
}

impl Region {
    /// The Region's number, as the Regulations write it.
    pub fn number(self) -> u8 {
        match self {
            Region::One => 1,
            Region::Two => 2,
            Region::Three => 3,
        }
    }
}

/// The Tropics of Cancer and Capricorn, in degrees of latitude.
const TROPIC: f64 = 23.44;

/// Where the Bering Strait boundary crosses 65°30′ N, in degrees east.
const BERING_LON: f64 = -(168.0 + 58.0 / 60.0 + 37.0 / 3600.0);

/// The countries the Regulations put in Region 1 whole, by Natural Earth's
/// `ADM0_A3` code.
const REGION_ONE: &[&str] = &[
    "ARM", "AZE", "RUS", "GEO", "KAZ", "MNG", "UZB", "KGZ", "TJK", "TKM", "TUR", "UKR",
];

/// Iran, which the Regulations put in Region 3 whole.
const IRAN: &str = "IRN";

/// Libya, whose part north of 30° N is in the Tropical Zone.
const LIBYA: &str = "LBY";

/// The Region a place is in.
pub fn region(lat: f64, lon: f64) -> Region {
    if REGION_ONE.iter().any(|c| in_country(c, lat, lon)) {
        return Region::One;
    }
    if in_country(IRAN, lat, lon) {
        return Region::Three;
    }
    match by_lines(lat, lon) {
        Region::Three if north_of_russia(lat, lon) => Region::One,
        r => r,
    }
}

/// Whether a place is in the Tropical Zone.
pub fn tropical(lat: f64, lon: f64) -> bool {
    match region(lat, lon) {
        Region::Two => lat.abs() <= TROPIC,
        _ => {
            (-35.0..=30.0).contains(&lat)
                || ((40.0..=80.0).contains(&lon) && (30.0..=40.0).contains(&lat))
                || (lat > 30.0 && in_country(LIBYA, lat, lon))
        }
    }
}

/// The Region by the three lines alone, before any country is moved.
fn by_lines(lat: f64, lon: f64) -> Region {
    let b = line_b(lat);
    let mut x = lon;
    while x < b {
        x += 360.0;
    }
    while x >= b + 360.0 {
        x -= 360.0;
    }
    if x < line_a(lat) {
        Region::One
    } else if x < line_c(lat) {
        Region::Three
    } else {
        Region::Two
    }
}

/// Line A's longitude at a latitude, in degrees east.
fn line_a(lat: f64) -> f64 {
    if lat >= 40.0 {
        40.0
    } else if lat >= TROPIC {
        arc_lon((40.0, 40.0), (TROPIC, 60.0), lat)
    } else {
        60.0
    }
}

/// Line B's longitude at a latitude, in degrees east (west negative).
fn line_b(lat: f64) -> f64 {
    if lat >= 72.0 {
        -10.0
    } else if lat >= 40.0 {
        arc_lon((72.0, -10.0), (40.0, -50.0), lat)
    } else if lat >= -10.0 {
        arc_lon((40.0, -50.0), (-10.0, -20.0), lat)
    } else {
        -20.0
    }
}

/// Line C's longitude at a latitude, in degrees east counted on past 180,
/// so that it always lies east of line A.
fn line_c(lat: f64) -> f64 {
    let lon = if lat >= 65.5 {
        BERING_LON
    } else if lat >= 50.0 {
        arc_lon((65.5, BERING_LON), (50.0, 165.0), lat)
    } else if lat >= 10.0 {
        arc_lon((50.0, 165.0), (10.0, -170.0), lat)
    } else {
        -120.0
    };
    if lon < 0.0 {
        lon + 360.0
    } else {
        lon
    }
}

fn unit(lat: f64, lon: f64) -> [f64; 3] {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
}

fn lat_lon(p: [f64; 3]) -> (f64, f64) {
    let lat = p[2].atan2(p[0].hypot(p[1])).to_degrees();
    (lat, p[1].atan2(p[0]).to_degrees())
}

/// The point a fraction `t` of the way along the great circle from `a` to `b`.
fn slerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let dot = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).clamp(-1.0, 1.0);
    let om = dot.acos();
    let (wa, wb) = (((1.0 - t) * om).sin() / om.sin(), (t * om).sin() / om.sin());
    [
        wa * a[0] + wb * b[0],
        wa * a[1] + wb * b[1],
        wa * a[2] + wb * b[2],
    ]
}

/// The longitude where the great-circle arc from `from` down to `to` (each
/// latitude, longitude; `from` the more northerly, the latitude falling all
/// the way) crosses `lat`.
fn arc_lon(from: (f64, f64), to: (f64, f64), lat: f64) -> f64 {
    let (a, b) = (unit(from.0, from.1), unit(to.0, to.1));
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if lat_lon(slerp(a, b, mid)).0 > lat {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lat_lon(slerp(a, b, (lo + hi) / 2.0)).1
}

/// A country's outline: its rings, each of (longitude, latitude) points.
struct Country {
    code: String,
    rings: Vec<Vec<(f64, f64)>>,
}

static EMBEDDED: &str = include_str!("itu_countries.geojson");

fn countries() -> &'static [Country] {
    static COUNTRIES: OnceLock<Vec<Country>> = OnceLock::new();
    COUNTRIES.get_or_init(|| parse(EMBEDDED).expect("the embedded countries are well formed"))
}

fn parse(geojson: &str) -> Option<Vec<Country>> {
    let doc: serde_json::Value = serde_json::from_str(geojson).ok()?;
    let mut out = Vec::new();
    for f in doc["features"].as_array()? {
        let code = f["properties"]["ADM0_A3"].as_str()?.to_string();
        let g = &f["geometry"];
        let polygons: Vec<&serde_json::Value> = match g["type"].as_str()? {
            "Polygon" => vec![&g["coordinates"]],
            "MultiPolygon" => g["coordinates"].as_array()?.iter().collect(),
            _ => return None,
        };
        let mut rings = Vec::new();
        for p in polygons {
            for ring in p.as_array()? {
                let points = ring
                    .as_array()?
                    .iter()
                    .map(|c| Some((c[0].as_f64()?, c[1].as_f64()?)))
                    .collect::<Option<Vec<_>>>()?;
                rings.push(points);
            }
        }
        out.push(Country { code, rings });
    }
    Some(out)
}

fn country(code: &str) -> Option<&'static Country> {
    countries().iter().find(|c| c.code == code)
}

fn wrap(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

/// Whether a place is inside the country (holes counted: inside an odd
/// number of its rings).
fn in_country(code: &str, lat: f64, lon: f64) -> bool {
    let Some(c) = country(code) else {
        return false;
    };
    let (x, y) = (wrap(lon), lat);
    let mut inside = false;
    for pts in &c.rings {
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
            if (yi > y) != (yj > y) && x < xi + (y - yi) * (xj - xi) / (yj - yi) {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

/// Whether the Russian Federation lies south of a place on its meridian and
/// none of it north: the sea along Russia's northern coast, and not the seas
/// Russia closes from the north (Okhotsk) or the side (Japan).
fn north_of_russia(lat: f64, lon: f64) -> bool {
    let Some(c) = country("RUS") else {
        return false;
    };
    let x = wrap(lon);
    let (mut south, mut north) = (false, false);
    for pts in &c.rings {
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let ((xi, yi), (xj, yj)) = (pts[i], pts[j]);
            if (xi > x) != (xj > x) {
                let y = yi + (x - xi) * (yj - yi) / (xj - xi);
                if y < lat {
                    south = true;
                } else {
                    north = true;
                }
            }
            j = i;
        }
    }
    south && !north
}

#[cfg(test)]
mod tests {
    use super::*;
    use Region::*;

    /// The countries the Regulations name, with Libya for the tropics.
    const NAMED: &[&str] = &[
        "ARM", "AZE", "RUS", "GEO", "KAZ", "MNG", "UZB", "KGZ", "TJK", "TKM", "TUR", "UKR", "IRN",
        "LBY",
    ];

    fn check(places: &[(&str, f64, f64, Region)], f: fn(f64, f64) -> Region) {
        let wrong: Vec<String> = places
            .iter()
            .filter(|&&(_, lat, lon, want)| f(lat, lon) != want)
            .map(|&(name, lat, lon, want)| format!("{name}: {:?}, not {want:?}", f(lat, lon)))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_regions_of_known_places() {
        check(
            &[
                ("Vienna", 48.21, 16.37, One),
                ("Moscow", 55.76, 37.62, One),
                ("Reykjavik", 64.15, -21.94, One),
                ("the Azores", 37.74, -25.67, One),
                ("Cape Verde", 14.93, -23.51, One),
                ("Riyadh", 24.71, 46.68, One),
                ("Muscat", 23.59, 58.41, One),
                ("New York", 40.71, -74.01, Two),
                ("Nuuk", 64.18, -51.72, Two),
                ("Tasiilaq", 65.61, -37.64, Two),
                ("Honolulu", 21.31, -157.86, Two),
                ("Anchorage", 61.22, -149.9, Two),
                ("Easter Island", -27.11, -109.35, Two),
                ("Tokyo", 35.68, 139.69, Three),
                ("Wellington", -41.29, 174.78, Three),
                ("Beijing", 39.9, 116.4, Three),
                ("Kabul", 34.53, 69.17, Three),
                ("Karachi", 24.86, 67.0, Three),
                ("Guam", 13.44, 144.79, Three),
                ("Tahiti", -17.53, -149.57, Three),
                ("Kiritimati", 1.87, -157.4, Three),
            ],
            region,
        );
    }

    #[test]
    fn the_countries_the_regulations_name_overrule_the_lines() {
        check(
            &[
                ("Tehran, Iran", 35.69, 51.39, Three),
                ("Tabriz, Iran, west of line A", 38.08, 46.29, Three),
                ("Almaty, Kazakhstan", 43.24, 76.95, One),
                ("Ulaanbaatar, Mongolia", 47.92, 106.92, One),
                ("Vladivostok, Russia", 43.12, 131.89, One),
                ("Novosibirsk, Russia", 55.03, 82.92, One),
                ("Petropavlovsk-Kamchatsky, Russia", 53.02, 158.65, One),
                ("Van, Turkey, east of line A", 38.5, 43.4, One),
                ("Yerevan, Armenia", 40.18, 44.51, One),
                ("Tashkent, Uzbekistan", 41.3, 69.24, One),
                ("Dushanbe, Tajikistan", 38.56, 68.79, One),
                ("Bishkek, Kyrgyzstan", 42.87, 74.59, One),
                ("Ashgabat, Turkmenistan", 37.96, 58.33, One),
                ("Baku, Azerbaijan", 40.41, 49.87, One),
                ("the sea north of Russia", 80.0, 100.0, One),
                ("the Sea of Japan", 40.0, 134.0, Three),
                ("the Sea of Okhotsk", 55.0, 150.0, Three),
            ],
            region,
        );
    }

    #[test]
    fn the_lines_hold_at_their_corners() {
        check(
            &[
                // Line A: 40 E down to 40 N, an arc to 60 E on the Tropic of
                // Cancer, 60 E to the South Pole.
                ("A, north", 60.0, 39.0, One),
                ("A, north", 60.0, 41.0, Three),
                ("A, its corner", 39.0, 40.5, One),
                ("A, its corner", 39.0, 42.0, Three),
                ("A, south", -30.0, 59.0, One),
                ("A, south", -30.0, 61.0, Three),
                // Line B: 10 W down to 72 N, arcs through 50 W 40 N and
                // 20 W 10 S, then 20 W.
                ("B, north", 80.0, -9.0, One),
                ("B, north", 80.0, -11.0, Two),
                ("B, its corner", 40.0, -49.0, One),
                ("B, its corner", 40.0, -51.0, Two),
                ("B, south", -40.0, -19.0, One),
                ("B, south", -40.0, -21.0, Two),
                // Line C: the Bering Strait, arcs through 165 E 50 N and
                // 170 W 10 N, along 10 N to 120 W, then 120 W.
                ("C, north", 70.0, -170.0, Three),
                ("C, north", 70.0, -168.0, Two),
                ("C, its corner", 50.0, 164.0, Three),
                ("C, its corner", 50.0, 166.0, Two),
                ("C, along 10 N", 9.0, -130.0, Three),
                ("C, along 10 N", 11.0, -130.0, Two),
                ("C, south", -30.0, -121.0, Three),
                ("C, south", -30.0, -119.0, Two),
            ],
            by_lines,
        );
    }

    #[test]
    fn the_tropical_zone() {
        for (name, lat, lon, want) in [
            ("Lagos", 6.52, 3.38, true),
            ("Brasília", -15.79, -47.88, true),
            ("Mexico City", 19.43, -99.13, true),
            ("Honolulu", 21.31, -157.86, true),
            ("Riyadh", 24.71, 46.68, true),
            ("Delhi", 28.61, 77.21, true),
            ("Cape Town", -33.92, 18.42, true),
            ("Sydney", -33.87, 151.21, true),
            ("Tehran, in the box 40 to 80 E", 35.69, 51.39, true),
            ("Kabul, in the box", 34.53, 69.17, true),
            ("Tripoli, Libya north of 30 N", 32.89, 13.19, true),
            ("Vienna", 48.21, 16.37, false),
            ("Tokyo", 35.68, 139.69, false),
            ("Miami, Region 2 north of Cancer", 25.76, -80.19, false),
            (
                "Buenos Aires, Region 2 south of Capricorn",
                -34.6,
                -58.38,
                false,
            ),
            ("Cairo, just north of 30 N", 30.04, 31.24, false),
            ("Tunis, beside Libya", 36.81, 10.18, false),
            ("Tashkent, north of the box", 41.3, 69.24, false),
            ("Melbourne, south of 35 S", -37.81, 144.96, false),
        ] {
            assert_eq!(tropical(lat, lon), want, "{name}");
        }
    }

    #[test]
    fn the_embedded_countries_are_the_ones_the_regulations_name() {
        let mut codes: Vec<&str> = countries().iter().map(|c| c.code.as_str()).collect();
        codes.sort_unstable();
        let mut named = NAMED.to_vec();
        named.sort_unstable();
        assert_eq!(codes, named);
        assert!(countries().iter().all(|c| !c.rings.is_empty()));
    }

    #[test]
    fn a_broken_file_is_refused() {
        assert!(parse("not json").is_none());
        assert!(parse(r#"{"features":[{"properties":{},"geometry":{}}]}"#).is_none());
    }

    /// Writes `itu_countries.geojson` from Natural Earth's full admin-0 file
    /// at 1:50m, named by `MONAS_NE_COUNTRIES`: the features the Regulations
    /// name, their geometry untouched, their properties cut to the code and
    /// the name.
    #[test]
    #[ignore]
    fn regenerate_the_itu_countries() {
        let path = std::env::var("MONAS_NE_COUNTRIES")
            .expect("MONAS_NE_COUNTRIES names ne_50m_admin_0_countries.geojson");
        let doc: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let features: Vec<serde_json::Value> = doc["features"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| NAMED.contains(&f["properties"]["ADM0_A3"].as_str().unwrap_or("")))
            .map(|f| {
                serde_json::json!({
                    "type": "Feature",
                    "properties": {
                        "ADM0_A3": f["properties"]["ADM0_A3"],
                        "NAME": f["properties"]["NAME"],
                    },
                    "geometry": f["geometry"],
                })
            })
            .collect();
        assert_eq!(features.len(), NAMED.len());
        let out = serde_json::json!({
            "type": "FeatureCollection",
            "name": "ne_50m_admin_0_countries, the countries the Radio Regulations name",
            "features": features,
        });
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/geo/itu_countries.geojson");
        std::fs::write(file, serde_json::to_string(&out).unwrap() + "\n").unwrap();
    }
}
