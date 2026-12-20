// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Made-up traffic over Budapest for the panels' tests and their renders:
//! fourteen aircraft, one chosen, one whose position is dated, one with half
//! a CPR pair, one with no position and no name; and the aerial's horizon as
//! a session would have measured it, with a sector nothing flew through.
//! None of it was received.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::geo::{sky, sphere};
use crate::signal::adsb::{
    Altitude, AltitudeSource, CprFormat, CprTimestamp, VelocityValue, VerticalRate,
    VerticalRateSource,
};
use crate::state::adsb::{
    Fix, Ground, Heard, NoPosition, Place, Readiness, Stamp, Track, HORIZON_BINS,
};
use crate::state::{SdrMetrics, StationField};

/// The station: Budapest.
pub(crate) const HOME: (f64, f64) = (47.4979, 19.0402);

/// The chosen aircraft's address.
pub(crate) const CHOSEN: u32 = 0x47_1F_8A;

/// 16 December 2026, 11:00 UTC: the sun low in the south over Budapest.
const NOON_MS: u64 = 1_797_418_800_000;

/// The sample's wall clock, while the guard lives.
pub(crate) struct Clock;

impl Drop for Clock {
    fn drop(&mut self) {
        super::CLOCK.with(|c| c.set(None));
    }
}

/// Hold the panels' wall clock at the sample's moment.
pub(crate) fn at_noon() -> Clock {
    super::CLOCK.with(|c| c.set(Some(NOON_MS)));
    Clock
}

/// One aircraft as the sample has it.
struct Flight {
    icao: u32,
    call: Option<&'static str>,
    /// Where it is from the station, and how high.
    at: Option<(f64, f64, i32)>,
    /// Its ground track and speed.
    course: Option<(f64, f64)>,
    climb_fpm: i32,
    /// How old its position is, seconds.
    position_age: f64,
}

fn stamp(now: Instant, ago_s: f64) -> Stamp {
    Stamp {
        epoch: 0,
        pair: 0,
        elapsed: Duration::ZERO,
        at: now
            .checked_sub(Duration::from_secs_f64(ago_s))
            .unwrap_or(now),
        unix_s: NOON_MS as f64 / 1000.0 - ago_s,
    }
}

fn heard<T>(value: T, stamp: Stamp) -> Option<Heard<T>> {
    Some(Heard { value, stamp })
}

fn track(f: &Flight, now: Instant) -> Track {
    let fresh = stamp(now, 0.4);
    let cpr = CprTimestamp {
        epoch: 0,
        first_pair: 0,
        elapsed: Duration::ZERO,
    };
    let place =
        f.at.map(|(bearing, km, _)| sphere::destination(HOME, bearing, km));
    let mut path = VecDeque::new();
    if let (Some((lat, lon)), Some((course, kt)), Some((_, _, feet))) = (place, f.course, f.at) {
        // Five minutes behind it, a point a second, each at the height it
        // had.
        let (e, n) = sky::east_north(HOME, (lat, lon));
        for back in (1..=300).rev() {
            let s = f64::from(back);
            let (pe, pn) = sky::ahead(e, n, course, kt, -s);
            let km = pe.hypot(pn);
            let bearing = pe.atan2(pn).to_degrees().rem_euclid(360.0);
            let (plat, plon) = sphere::destination(HOME, bearing, km);
            path.push_back(Heard {
                value: Place {
                    latitude_deg: plat,
                    longitude_deg: plon,
                    feet: Some(feet - (f.climb_fpm as f64 * s / 60.0) as i32),
                },
                stamp: stamp(now, f.position_age + s),
            });
        }
    }
    Track {
        icao: f.icao,
        first: stamp(now, 300.0),
        last: fresh,
        frames: 412,
        callsign: f.call.and_then(|c| heard(c.to_string(), stamp(now, 3.1))),
        category: heard((4, 3), stamp(now, 3.1)),
        baro: f
            .at
            .and_then(|(_, _, feet)| heard(Altitude::Feet(feet), stamp(now, 0.1))),
        gnss: None,
        ground: f.course.and_then(|(course, kt)| {
            heard(
                Ground {
                    speed_kt: kt,
                    track_deg: Some(course),
                },
                fresh,
            )
        }),
        air: None,
        vertical: f.course.and_then(|_| {
            heard(
                VerticalRate {
                    source: VerticalRateSource::Barometric,
                    feet_per_minute: VelocityValue::Nominal(f.climb_fpm),
                },
                fresh,
            )
        }),
        position: place.and_then(|(lat, lon)| {
            heard(
                Fix {
                    latitude_deg: lat,
                    longitude_deg: lon,
                    source: AltitudeSource::Barometric,
                    even: cpr,
                    odd: cpr,
                },
                stamp(now, f.position_age),
            )
        }),
        unresolved: NoPosition::NotHeard,
        path,
        levels: (0..40)
            .map(|i| Heard {
                value: 0.35 + 0.3 * ((i as f32) * 0.7).sin().abs(),
                stamp: stamp(now, f64::from(40 - i) * 0.5),
            })
            .collect(),
    }
}

/// The busy sky: fourteen aircraft, the chosen one high in the south west
/// and coming closer.
pub(crate) fn busy() -> SdrMetrics {
    let mut m = SdrMetrics::fixture().streaming();
    m.home
        .set(StationField::Latitude, &HOME.0.to_string())
        .unwrap();
    m.home
        .set(StationField::Longitude, &HOME.1.to_string())
        .unwrap();
    m.radio.frequency = 1_090_000_000;
    m.radio.config_sample_rate = 2_500_000.0;
    m.adsb.readiness = Readiness::Listening;
    let now = Instant::now();
    let flight = |icao, call, at, course, climb_fpm| Flight {
        icao,
        call,
        at,
        course,
        climb_fpm,
        position_age: 0.4,
    };
    let flights = [
        flight(
            CHOSEN,
            Some("WZZ2417"),
            Some((230.0, 12.1, 36_000)),
            Some((62.0, 447.0)),
            0,
        ),
        flight(
            0x44_0A_61,
            Some("AUA72R"),
            Some((145.0, 17.0, 7_000)),
            Some((330.0, 250.0)),
            2_000,
        ),
        flight(
            0x40_0F_2A,
            Some("BAW886"),
            Some((300.0, 37.0, 36_000)),
            Some((290.0, 460.0)),
            0,
        ),
        flight(
            0x48_AE_01,
            Some("LOT5AB"),
            Some((20.0, 134.0, 33_000)),
            Some((180.0, 430.0)),
            0,
        ),
        flight(
            0x4C_A9_C2,
            Some("RYR8KX"),
            Some((75.0, 44.0, 8_000)),
            Some((250.0, 280.0)),
            -500,
        ),
        flight(
            0x4B_A9_D1,
            Some("THY1MJ"),
            Some((160.0, 130.0, 37_000)),
            Some((300.0, 450.0)),
            0,
        ),
        flight(
            0x06_A1_E3,
            Some("QTR9V"),
            Some((250.0, 140.0, 38_000)),
            Some((120.0, 480.0)),
            0,
        ),
        flight(
            0x47_A1_1B,
            Some("HAKVX"),
            Some((280.0, 22.0, 3_000)),
            Some((130.0, 160.0)),
            0,
        ),
        flight(
            0x3C_65_89,
            Some("DLH5EP"),
            Some((320.0, 76.0, 35_000)),
            Some((131.0, 440.0)),
            0,
        ),
        flight(
            0x4B_18_13,
            Some("SWR3LC"),
            Some((340.0, 112.0, 36_000)),
            Some((152.0, 455.0)),
            0,
        ),
        flight(
            0x40_07_F1,
            Some("EZY61PH"),
            Some((60.0, 94.0, 34_000)),
            None,
            0,
        ),
        Flight {
            position_age: 25.0,
            ..flight(
                0x48_4C_55,
                Some("KLM1985"),
                Some((200.0, 60.0, 30_000)),
                Some((20.0, 420.0)),
                0,
            )
        },
        flight(0x3C_64_A2, Some("DLH4TN"), None, None, 0),
        flight(0x4B_1A_2C, None, None, None, 0),
    ];
    for f in &flights {
        let mut t = track(f, now);
        if f.call == Some("DLH4TN") {
            t.baro = heard(Altitude::Feet(34_000), stamp(now, 0.6));
            t.unresolved = NoPosition::LoneHalf(CprFormat::Even);
        }
        m.adsb.tracks.insert(f.icao, Arc::new(t));
        m.adsb.received += 412;
    }
    m.adsb.view.selected = Some(CHOSEN);
    // The session's measured horizon: low to the south and west, the
    // buildings to the north higher, and the east beyond the hill never
    // heard through.
    for (bin, low) in m.adsb.horizon.iter_mut().enumerate().take(HORIZON_BINS) {
        let b = bin as f64;
        *low = if (95.0..135.0).contains(&b) || b >= 350.0 {
            None
        } else {
            let hills = 0.6 * (b.to_radians() * 7.0).sin() + 0.4 * (b.to_radians() * 17.0).cos();
            let north = if b < 60.0 || b > 300.0 { 1.6 } else { 0.0 };
            Some((1.4 + hills + north) as f32)
        };
    }
    m
}
