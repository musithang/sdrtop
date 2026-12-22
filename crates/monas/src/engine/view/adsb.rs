// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! ADS-B: the aircraft heard, each field with its age, where to look for
//! each, and when a straight course brings each closest.
//!
//! **Every field is its own reading** with the age of the frame that said
//! it, because an aircraft's callsign, height, speed and position come in
//! different frames at different rates (`state::adsb`). A field never heard
//! is absent and says so; none is filled in from another.
//!
//! **Where to look is worked from the listener's position** and the
//! aircraft's newest position and height, on the sphere (`geo::sky`). No
//! station position, no direction: the reason names where to set one.
//!
//! **The closest point is a forecast**, and is labelled as one everywhere it
//! appears: a straight line from the newest position along the newest ground
//! track at the newest ground speed, [`FORECAST`]. It needs a fresh position
//! and a ground vector; an airspeed is not a ground speed and is never used.
//!
//! **An aircraft is listed from its second frame.** One frame alone can be
//! noise that passed the checksum by chance (`state::adsb::FRAMES_TO_LIST`).
//!
//! The aircraft are listed in the order the screen lists them: those still
//! to come closest, soonest first; then those that have passed, most recent
//! first; then those with no course to forecast; then the unplaced.

use serde::Serialize;

use super::pager::Feed;
use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::geo::sky;
use crate::signal::adsb::{
    AirspeedKind, Altitude, CprPairError, VelocityValue, VerticalRateSource,
};
use crate::state::adsb::{Heard, NoPosition, Readiness, Track, POSITION_FRESH};
use crate::state::SdrMetrics;

/// What a forecast says it is, wherever it is shown.
pub const FORECAST: &str = "if it holds its course";

/// Metres in a foot.
const FOOT_M: f64 = 0.3048;

/// Where a station position is set, for the readings that need one.
pub const NO_STATION: &str = "no station position: set it under Options \u{203a} Station";

/// The receiver's summary, for the snapshot.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Adsb {
    /// `waiting`, `listening`, `wrong_centre` or `unsupported_rate`.
    pub readiness: &'static str,
    /// What to do about it, in words, when it is not listening.
    pub readiness_detail: Option<String>,
    /// Frames accepted this session, including any let go.
    pub received_session: u64,
    /// Aircraft heard within the time they are kept, each at least twice.
    pub tracked: usize,
    /// Aircraft with a fresh position.
    pub placed: usize,
    pub funnel: Funnel,
    pub feed: Feed,
}

/// What the receiver made of every preamble it found, over the session.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Funnel {
    /// Passed the CRC; no bit is ever repaired.
    pub accepted: u64,
    /// Candidates that looked like DF17 and failed the CRC.
    pub crc_rejected: u64,
    /// Candidates whose header was another downlink format.
    pub unsupported_format: u64,
    /// Too short to read: cut off by the end of a receive epoch.
    pub incomplete: u64,
    /// Candidates close together that read as different valid frames:
    /// neither is believed.
    pub ambiguous: u64,
}

/// The aircraft, for their own route and for the screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Aircraft {
    pub aircraft: Vec<Plane>,
}

/// The flight's callsign, as its identification frame spelled it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Callsign {
    pub text: String,
    /// Since the frame that said it, as every `age_s` here.
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct GroundSpeed {
    /// Over the ground, from the aircraft's own velocity frame.
    pub knots: f64,
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Course {
    /// Degrees clockwise from true north, over the ground.
    pub degrees: f64,
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Height {
    /// Above the standard pressure level for `barometric`, above the
    /// ellipsoid for `geometric`.
    pub feet: i32,
    /// `barometric` (pressure altitude, uncorrected) or `geometric` (GNSS).
    pub source: &'static str,
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Climb {
    /// Below zero descending.
    pub feet_per_minute: i32,
    /// `barometric` or `geometric`.
    pub source: &'static str,
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Airspeed {
    /// `indicated` or `true`.
    pub kind: &'static str,
    /// Through the air: never a ground speed.
    pub knots: i32,
    pub age_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Position {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    /// Younger than the freshness limit: where it is, rather than where it
    /// was.
    pub fresh: bool,
    pub age_s: f64,
}

/// Where to look, from the station, on the sphere.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Look {
    /// Degrees clockwise from true north.
    pub bearing_deg: f64,
    /// Degrees above the geometric horizon, refraction aside.
    pub elevation_deg: f64,
    /// Along the ground.
    pub distance_km: f64,
}

/// The closest point of the course, as forecast.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Pass {
    /// Seconds from now; below zero when it has passed.
    pub in_s: f64,
    /// From the station, along the ground.
    pub distance_km: f64,
    /// Where to look then.
    pub bearing_deg: f64,
    pub elevation_deg: f64,
    /// [`FORECAST`].
    pub basis: &'static str,
}

/// A resolved position behind the aircraft.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PathPoint {
    pub age_s: f64,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    /// The height the aircraft had last said when this position was
    /// resolved, or null before it had said one.
    pub feet: Option<i32>,
}

/// How clearly one frame stood out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Level {
    pub age_s: f64,
    /// The preamble's pulses over its gaps, 0 to 1: a relative level, not a
    /// power.
    pub contrast: f32,
}

/// One aircraft.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plane {
    /// The 24-bit ICAO address, six hex digits.
    pub icao: String,
    /// Accepted frames from it while it has been tracked.
    pub frames: u64,
    /// Since the newest frame of any kind.
    pub heard_s: f64,
    pub callsign: Reading<Callsign>,
    pub height: Reading<Height>,
    pub climb: Reading<Climb>,
    pub ground_speed: Reading<GroundSpeed>,
    pub course: Reading<Course>,
    pub airspeed: Reading<Airspeed>,
    pub position: Reading<Position>,
    pub look: Reading<Look>,
    pub closest: Reading<Pass>,
    /// Oldest first.
    pub path: Vec<PathPoint>,
    /// Each frame's preamble contrast, oldest first.
    pub levels: Vec<Level>,
}

impl Plane {
    /// The name the screen shows: the callsign, else the address.
    pub fn name(&self) -> &str {
        self.callsign
            .value()
            .map_or(&self.icao, |c| c.text.as_str())
    }

    /// The ICAO address as a number.
    pub fn address(&self) -> u32 {
        u32::from_str_radix(&self.icao, 16).unwrap_or(0)
    }
}

/// The receiver's group for the snapshot.
pub fn adsb(m: &SdrMetrics, clock: Clock) -> Group<Adsb> {
    let a = &m.adsb;
    let (readiness, readiness_detail) = readiness(a.readiness);
    let tracked = a.tracks.values().filter(|t| t.listed()).count();
    let placed = a
        .tracks
        .values()
        .filter(|t| t.listed())
        .filter(|t| {
            t.position
                .as_ref()
                .is_some_and(|p| clock.now.saturating_duration_since(p.stamp.at) <= POSITION_FRESH)
        })
        .count();
    Group {
        testimony: testimony(m, clock),
        readings: Adsb {
            readiness,
            readiness_detail,
            received_session: a.received,
            tracked,
            placed,
            funnel: Funnel {
                accepted: a.stats.accepted,
                crc_rejected: a.stats.crc_rejected,
                unsupported_format: a.stats.unsupported_format,
                incomplete: a.stats.incomplete,
                ambiguous: a.stats.ambiguous,
            },
            feed: Feed::of(&a.feed),
        },
    }
}

/// The readiness by name, and what to do about it in words.
pub fn readiness(r: Readiness) -> (&'static str, Option<String>) {
    match r {
        Readiness::Waiting => ("waiting", Some("no samples from the radio yet".into())),
        Readiness::Listening => ("listening", None),
        Readiness::WrongCentre { centre_hz } => (
            "wrong_centre",
            Some(format!(
                "tuned to {:.3} MHz: ADS-B is read at 1090.000 MHz exactly",
                centre_hz as f64 / 1e6
            )),
        ),
        Readiness::UnsupportedRate { rate_hz } => (
            "unsupported_rate",
            Some(format!(
                "running at {:.3} MS/s: the ADS-B receiver keeps up live only at 2.5 MS/s",
                rate_hz / 1e6
            )),
        ),
    }
}

/// Every aircraft, in the screen's order.
pub fn aircraft(m: &SdrMetrics, clock: Clock) -> Group<Aircraft> {
    let home = m.home.position();
    let mut planes: Vec<Plane> = m
        .adsb
        .tracks
        .values()
        .filter(|t| t.listed())
        .map(|t| plane(t, home, clock))
        .collect();
    planes.sort_by(|a, b| rank(a).total_cmp(&rank(b)).then(a.icao.cmp(&b.icao)));
    Group {
        testimony: testimony(m, clock),
        readings: Aircraft { aircraft: planes },
    }
}

/// The screen's order as one number: coming first by when, then passed by
/// how long ago, then the rest.
fn rank(p: &Plane) -> f64 {
    match (&p.closest, &p.position) {
        (Reading::Value(c), _) if c.in_s >= 0.0 => c.in_s,
        (Reading::Value(c), _) => 1e7 - c.in_s,
        (_, Reading::Value(_)) => 2e7 + p.heard_s,
        _ => 3e7 + p.heard_s,
    }
}

fn age<T>(h: &Heard<T>, clock: Clock) -> f64 {
    clock
        .now
        .saturating_duration_since(h.stamp.at)
        .as_secs_f64()
}

/// The reading `f` makes of a heard value and its age, or `why` not.
fn dated<T, U>(
    h: &Option<Heard<T>>,
    clock: Clock,
    f: impl FnOnce(&T, f64) -> Option<U>,
    why: &str,
) -> Reading<U> {
    Reading::of(h.as_ref().and_then(|h| f(&h.value, age(h, clock))), || {
        why.into()
    })
}

/// Why there is no position, in words.
pub fn unplaced(n: NoPosition) -> String {
    match n {
        NoPosition::NotHeard => "no position heard yet".into(),
        NoPosition::LoneHalf(_) => "one CPR half heard, the other not yet".into(),
        NoPosition::Refused(CprPairError::Stale) => {
            "the CPR halves came more than 10 s apart".into()
        }
        NoPosition::Refused(CprPairError::DifferentLongitudeZones) => {
            "the CPR halves fall in different longitude zones".into()
        }
        NoPosition::Refused(_) => "the CPR halves could not be paired".into(),
    }
}

fn plane(t: &Track, home: Option<(f64, f64)>, clock: Clock) -> Plane {
    // Pressure altitude first: it is what the aircraft flies by and what
    // every frame of the position carries; GNSS height only without it.
    let (heard, source) = match (&t.baro, &t.gnss) {
        (Some(h), _) => (Some(h), "barometric"),
        (None, Some(h)) => (Some(h), "geometric"),
        (None, None) => (None, ""),
    };
    let height = match heard.map(|h| (h.value, age(h, clock))) {
        Some((Altitude::Feet(feet), age_s)) => Reading::Value(Height {
            feet,
            source,
            age_s,
        }),
        Some((Altitude::Gillham { .. }, _)) => {
            Reading::Absent("altitude in Gillham code, not decoded".into())
        }
        _ => Reading::Absent("no altitude heard".into()),
    };
    let climb = dated(
        &t.vertical,
        clock,
        |v, age_s| match v.feet_per_minute {
            VelocityValue::Nominal(feet_per_minute) => Some(Climb {
                feet_per_minute,
                source: match v.source {
                    VerticalRateSource::Barometric => "barometric",
                    VerticalRateSource::NonBarometric => "geometric",
                },
                age_s,
            }),
            _ => None,
        },
        "no vertical rate heard",
    );
    let ground_speed = dated(
        &t.ground,
        clock,
        |g, age_s| {
            Some(GroundSpeed {
                knots: g.speed_kt,
                age_s,
            })
        },
        "no ground speed heard",
    );
    let course = dated(
        &t.ground,
        clock,
        |g, age_s| g.track_deg.map(|degrees| Course { degrees, age_s }),
        "no ground track heard",
    );
    let airspeed = dated(
        &t.air,
        clock,
        |a, age_s| match a.speed_kt {
            VelocityValue::Nominal(knots) => Some(Airspeed {
                kind: match a.kind {
                    AirspeedKind::Indicated => "indicated",
                    AirspeedKind::True => "true",
                },
                knots,
                age_s,
            }),
            _ => None,
        },
        "no airspeed heard",
    );
    let position = match &t.position {
        Some(p) => Reading::Value(Position {
            latitude_deg: p.value.latitude_deg,
            longitude_deg: p.value.longitude_deg,
            fresh: clock.now.saturating_duration_since(p.stamp.at) <= POSITION_FRESH,
            age_s: age(p, clock),
        }),
        None => Reading::Absent(unplaced(t.unresolved)),
    };
    let feet = height.value().map(|h| h.feet);
    let fix = position.value();
    let look = match (home, fix, feet) {
        (None, _, _) => Reading::Absent(NO_STATION.into()),
        (_, None, _) => Reading::Absent(unplaced(t.unresolved)),
        (_, _, None) => Reading::Absent("no altitude heard".into()),
        (Some(home), Some(p), Some(feet)) => {
            let l = sky::look(
                home,
                (p.latitude_deg, p.longitude_deg),
                f64::from(feet) * FOOT_M,
            );
            Reading::Value(Look {
                bearing_deg: l.bearing_deg,
                elevation_deg: l.elevation_deg,
                distance_km: l.distance_km,
            })
        }
    };
    let ground = t.ground.as_ref().map(|g| g.value);
    let climb_fpm = climb.value().map_or(0, |c| c.feet_per_minute);
    let closest = match (home, fix, feet, ground) {
        (None, ..) => Reading::Absent(NO_STATION.into()),
        (_, None, ..) => Reading::Absent(unplaced(t.unresolved)),
        (_, Some(p), ..) if !p.fresh => {
            Reading::Absent(format!("the position is {:.0} s old", p.age_s))
        }
        (_, _, None, _) => Reading::Absent("no altitude heard".into()),
        (_, _, _, None) => Reading::Absent("no ground velocity heard, so no forecast".into()),
        (Some(home), Some(p), Some(feet), Some(g)) => match g.track_deg {
            None => Reading::Absent("standing still, so no forecast".into()),
            Some(track) => {
                let (e, n) = sky::east_north(home, (p.latitude_deg, p.longitude_deg));
                let c = sky::closest(e, n, track, g.speed_kt);
                let (ce, cn) = sky::ahead(e, n, track, g.speed_kt, c.in_s);
                // The climb is carried along too: a level course stays
                // level, a descent comes lower.
                let feet = f64::from(feet) + f64::from(climb_fpm) * c.in_s / 60.0;
                let l = sky::look_at(ce, cn, feet.max(0.0) * FOOT_M);
                Reading::Value(Pass {
                    // The course is from where it was heard, `age_s` ago.
                    in_s: c.in_s - p.age_s,
                    distance_km: c.distance_km,
                    bearing_deg: l.bearing_deg,
                    elevation_deg: l.elevation_deg,
                    basis: FORECAST,
                })
            }
        },
    };
    Plane {
        icao: format!("{:06X}", t.icao),
        frames: t.frames,
        heard_s: clock.now.saturating_duration_since(t.last.at).as_secs_f64(),
        callsign: dated(
            &t.callsign,
            clock,
            |c, age_s| {
                Some(Callsign {
                    text: c.clone(),
                    age_s,
                })
            },
            "no identification heard",
        ),
        height,
        climb,
        ground_speed,
        course,
        airspeed,
        position,
        look,
        closest,
        path: t
            .path
            .iter()
            .map(|h| PathPoint {
                age_s: age(h, clock),
                latitude_deg: h.value.latitude_deg,
                longitude_deg: h.value.longitude_deg,
                feet: h.value.feet,
            })
            .collect(),
        levels: t
            .levels
            .iter()
            .map(|h| Level {
                age_s: age(h, clock),
                contrast: h.value,
            })
            .collect(),
    }
}

fn testimony(m: &SdrMetrics, clock: Clock) -> Testimony {
    Testimony::resolve(
        m,
        Staleness::NotStreaming,
        None,
        m.adsb.feed.last_block.map(|t| clock.unix_ms_of(t)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::adsb::testing::{IDENTIFICATION, POSITION_EVEN, POSITION_ODD, VELOCITY_AIR};
    use crate::signal::adsb::Df17Frame;
    use crate::state::adsb::Stamp;
    use std::time::{Duration, Instant};

    fn frame(bytes: [u8; 14]) -> Df17Frame {
        Df17Frame::try_from(bytes.as_slice()).unwrap()
    }

    fn stamp(base: Instant, seconds: f64) -> Stamp {
        Stamp {
            epoch: 0,
            pair: (seconds * 2.5e6) as u64,
            elapsed: Duration::from_secs_f64(seconds),
            at: base + Duration::from_secs_f64(seconds),
            unix_s: 1.8e9 + seconds,
        }
    }

    fn clock_at(at: Instant) -> Clock {
        Clock {
            now: at,
            unix_ms: 1_800_000_000_000,
        }
    }

    /// 40621D placed by the published pair, seen from a station 30 km south
    /// of it: a direction to look, and a height with its source.
    fn placed(home: Option<(f64, f64)>) -> (SdrMetrics, Instant) {
        let base = Instant::now();
        let mut m = SdrMetrics::fixture();
        if let Some((lat, lon)) = home {
            m.home
                .set(crate::state::StationField::Latitude, &lat.to_string())
                .unwrap();
            m.home
                .set(crate::state::StationField::Longitude, &lon.to_string())
                .unwrap();
        }
        let home = m.home.position();
        m.adsb
            .heard(&frame(POSITION_ODD), 0.6, stamp(base, 0.0), home);
        m.adsb
            .heard(&frame(POSITION_EVEN), 0.6, stamp(base, 2.0), home);
        (m, base)
    }

    #[test]
    fn a_placed_aircraft_is_given_a_direction_from_the_station() {
        let (m, base) = placed(Some((51.99, 3.92)));
        let g = aircraft(&m, clock_at(base + Duration::from_secs(3)));
        let p = &g.readings.aircraft[0];
        assert_eq!(p.icao, "40621D");
        let look = p.look.value().unwrap();
        assert!(
            look.bearing_deg < 1.0 || look.bearing_deg > 359.0,
            "{look:?}"
        );
        assert!((look.distance_km - 29.7).abs() < 0.5, "{look:?}");
        assert!(look.elevation_deg > 15.0 && look.elevation_deg < 25.0);
        let h = p.height.value().unwrap();
        assert_eq!((h.feet, h.source), (38_000, "barometric"));
        assert!((h.age_s - 1.0).abs() < 1e-6);
        assert!(p.position.value().unwrap().fresh);
    }

    /// Without a station position there is nowhere to look from, and the
    /// reading says where to set one.
    #[test]
    fn without_a_station_there_is_no_direction() {
        let (m, base) = placed(None);
        let g = aircraft(&m, clock_at(base + Duration::from_secs(3)));
        assert_eq!(g.readings.aircraft[0].look.absent(), Some(NO_STATION));
        assert_eq!(g.readings.aircraft[0].closest.absent(), Some(NO_STATION));
    }

    /// No ground velocity, no forecast; an airspeed never stands in for one.
    #[test]
    fn an_airspeed_gives_no_forecast() {
        let (mut m, base) = placed(Some((51.99, 3.92)));
        let home = m.home.position();
        m.adsb
            .heard(&frame(VELOCITY_AIR), 0.6, stamp(base, 2.5), home);
        let g = aircraft(&m, clock_at(base + Duration::from_secs(3)));
        let p = g
            .readings
            .aircraft
            .iter()
            .find(|p| p.icao == "40621D")
            .unwrap();
        assert_eq!(
            p.closest.absent(),
            Some("no ground velocity heard, so no forecast")
        );
        assert!(p.ground_speed.absent().is_some());
    }

    /// A position past its freshness is dated, and forecasts nothing.
    #[test]
    fn an_old_position_is_dated_and_forecasts_nothing() {
        let (m, base) = placed(Some((51.99, 3.92)));
        let g = aircraft(&m, clock_at(base + Duration::from_secs(40)));
        let p = &g.readings.aircraft[0];
        assert!(!p.position.value().unwrap().fresh);
        assert!(
            p.look.value().is_some(),
            "where it was is still where to look from"
        );
        assert!(p.closest.absent().unwrap().contains("old"));
    }

    /// An unplaced aircraft says why, and is listed after the placed.
    #[test]
    fn the_unplaced_say_why_and_come_last() {
        let (mut m, base) = placed(Some((51.99, 3.92)));
        let home = m.home.position();
        for at in [2.5, 2.6] {
            m.adsb
                .heard(&frame(IDENTIFICATION), 0.6, stamp(base, at), home);
        }
        let g = aircraft(&m, clock_at(base + Duration::from_secs(3)));
        let last = g.readings.aircraft.last().unwrap();
        assert_eq!(last.name(), "KLM1023");
        assert_eq!(last.position.absent(), Some("no position heard yet"));
    }

    /// One frame may be noise that passed the checksum by chance: its
    /// aircraft is counted as a frame and listed only from the second.
    #[test]
    fn a_single_frame_lists_no_aircraft() {
        let base = Instant::now();
        let clock = clock_at(base + Duration::from_secs(3));
        let mut m = SdrMetrics::fixture();
        m.adsb
            .heard(&frame(IDENTIFICATION), 0.3, stamp(base, 1.0), None);
        assert!(aircraft(&m, clock).readings.aircraft.is_empty());
        let s = adsb(&m, clock).readings;
        assert_eq!((s.tracked, s.received_session), (0, 1));

        m.adsb
            .heard(&frame(IDENTIFICATION), 0.3, stamp(base, 2.0), None);
        assert_eq!(aircraft(&m, clock).readings.aircraft.len(), 1);
        assert_eq!(adsb(&m, clock).readings.tracked, 1);
    }

    /// The summary counts what is tracked and what is placed, and says why
    /// a radio tuned elsewhere is not listening.
    #[test]
    fn the_summary_counts_and_says_why_it_is_not_listening() {
        let (mut m, base) = placed(Some((51.99, 3.92)));
        m.adsb.readiness = Readiness::WrongCentre {
            centre_hz: 1_089_975_000,
        };
        let s = adsb(&m, clock_at(base + Duration::from_secs(3))).readings;
        assert_eq!((s.tracked, s.placed, s.received_session), (1, 1, 2));
        assert_eq!(s.readiness, "wrong_centre");
        assert!(s.readiness_detail.unwrap().contains("1089.975 MHz"));
    }

    /// 40621D heading due south at 360 knots, level: built for this test,
    /// subtype 1, its parity computed with the Mode S generator.
    const SOUTHBOUND: [u8; 14] = [
        0x8D, 0x40, 0x62, 0x1D, 0x99, 0x00, 0x01, 0xAD, 0x30, 0x04, 0x00, 0xEA, 0x4F, 0x52,
    ];

    /// Heading straight for a station about 30 km south, it comes closest
    /// right above it in about two and a half minutes, nearly straight up,
    /// and the forecast says what it is.
    #[test]
    fn a_course_toward_the_station_is_forecast_overhead() {
        let (mut m, base) = placed(Some((51.99, 3.92)));
        let home = m.home.position();
        m.adsb
            .heard(&frame(SOUTHBOUND), 0.6, stamp(base, 2.5), home);
        let g = aircraft(&m, clock_at(base + Duration::from_secs(3)));
        let p = &g.readings.aircraft[0];
        let gs = p.ground_speed.value().unwrap().knots;
        assert!((gs - 360.0).abs() < 1e-9);
        let c = p.closest.value().unwrap();
        assert!((c.in_s - 160.0).abs() < 3.0, "{c:?}");
        assert!(c.distance_km < 0.5, "{c:?}");
        assert!(c.elevation_deg > 85.0, "{c:?}");
        assert_eq!(c.basis, FORECAST);
        assert_eq!(serde_json::to_value(c).unwrap()["basis"], FORECAST);
    }
}
