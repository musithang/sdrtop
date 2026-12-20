// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Where a thing in the air is, seen from the ground: the direction to turn
//! to and how high to look, and when a straight course brings it closest.
//!
//! **The elevation is the sphere's.** A place `d` away along the ground and
//! `h` above it is seen at the angle a straight line from the listener's eye
//! makes with the horizon, and the ground falls away beneath that line: at
//! 250 km an airliner at 11 km is under a degree and a half up, not the
//! two and a half a flat Earth would give. Refraction lifts very low things
//! a little further; it is left out, and nothing here is shown finer than a
//! degree.
//!
//! **The closest point is a straight line's**, on a plane laid flat at the
//! listener: within the few hundred kilometres an aircraft is heard from,
//! the plane is off from the sphere by less than the course itself will
//! change. It says where the course leads if nothing changes, which is all
//! it can say.

use super::sphere::{bearing_deg, distance_km, EARTH_KM};

/// A knot, in kilometres a second.
const KNOT_KM_S: f64 = 1.852 / 3600.0;

/// Where to look for a thing in the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Degrees clockwise from true north, 0 to 360.
    pub bearing_deg: f64,
    /// Degrees above the horizon: 90 straight up, below zero beyond it.
    pub elevation_deg: f64,
    /// Along the ground, km.
    pub distance_km: f64,
}

/// Where `place` at `height_m` above the sphere is seen from `home`, on the
/// ground. Positions are latitude and longitude in degrees.
pub fn look(home: (f64, f64), place: (f64, f64), height_m: f64) -> Look {
    let distance_km = distance_km(home, place);
    Look {
        bearing_deg: bearing_deg(home, place),
        elevation_deg: elevation_deg(distance_km, height_m),
        distance_km,
    }
}

/// The angle above the horizon of a point `height_m` up and `distance_km`
/// away along the ground.
fn elevation_deg(distance_km: f64, height_m: f64) -> f64 {
    let angle = distance_km / EARTH_KM;
    (angle.cos() - EARTH_KM / (EARTH_KM + height_m / 1000.0))
        .atan2(angle.sin())
        .to_degrees()
}

/// How far east and north of `home` a place is, km, on the plane laid flat
/// at `home`.
pub fn east_north(home: (f64, f64), place: (f64, f64)) -> (f64, f64) {
    let km = distance_km(home, place);
    let b = bearing_deg(home, place).to_radians();
    (km * b.sin(), km * b.cos())
}

/// When a straight course comes closest, and how close.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closest {
    /// Seconds from now: below zero when it has already passed.
    pub in_s: f64,
    /// Along the ground at that moment, km.
    pub distance_km: f64,
}

/// The closest point of a straight course at `speed_kt` on `track_deg`
/// (degrees clockwise from true north) from a place `east_km` and
/// `north_km` from the listener. Standing still, the closest point is now.
pub fn closest(east_km: f64, north_km: f64, track_deg: f64, speed_kt: f64) -> Closest {
    let speed = speed_kt * KNOT_KM_S;
    if speed <= 0.0 {
        return Closest {
            in_s: 0.0,
            distance_km: east_km.hypot(north_km),
        };
    }
    let (dx, dy) = (track_deg.to_radians().sin(), track_deg.to_radians().cos());
    let along = -(east_km * dx + north_km * dy);
    Closest {
        in_s: along / speed,
        distance_km: (east_km * dy - north_km * dx).abs(),
    }
}

/// Where a straight course from `east_km`, `north_km` is `seconds` later.
pub fn ahead(
    east_km: f64,
    north_km: f64,
    track_deg: f64,
    speed_kt: f64,
    seconds: f64,
) -> (f64, f64) {
    let km = speed_kt * KNOT_KM_S * seconds;
    let t = track_deg.to_radians();
    (east_km + km * t.sin(), north_km + km * t.cos())
}

/// [`look`] for a place given east and north of `home`, km, as [`ahead`]
/// gives it.
pub fn look_at(east_km: f64, north_km: f64, height_m: f64) -> Look {
    let distance_km = east_km.hypot(north_km);
    Look {
        bearing_deg: if distance_km == 0.0 {
            0.0
        } else {
            east_km.atan2(north_km).to_degrees().rem_euclid(360.0)
        },
        elevation_deg: elevation_deg(distance_km, height_m),
        distance_km,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::sphere::destination;

    const HOME: (f64, f64) = (47.5, 19.04);
    const CRUISE_M: f64 = 10_973.0; // 36 000 ft

    fn at(bearing: f64, km: f64) -> (f64, f64) {
        destination(HOME, bearing, km)
    }

    /// Straight overhead is straight up, whatever the height.
    #[test]
    fn overhead_is_ninety_degrees_up() {
        let l = look(HOME, HOME, CRUISE_M);
        assert!((l.elevation_deg - 90.0).abs() < 1e-9);
        assert_eq!(l.distance_km, 0.0);
    }

    /// Near, the sphere hardly matters: 12.6 km out at 36 000 ft is about
    /// 41 degrees up, where a flat Earth puts it.
    #[test]
    fn near_the_elevation_is_the_flat_earths() {
        let l = look(HOME, at(225.0, 12.6), CRUISE_M);
        assert!((l.elevation_deg - 41.0).abs() < 0.1, "{l:?}");
        assert!((l.bearing_deg - 225.0).abs() < 0.01);
    }

    /// Far, the ground falls away: 250 km out at 36 000 ft is about 1.4
    /// degrees up, not the 2.5 a flat Earth would give.
    #[test]
    fn far_the_curve_of_the_earth_lowers_it() {
        let l = look(HOME, at(90.0, 250.0), CRUISE_M);
        assert!((l.elevation_deg - 1.39).abs() < 0.02, "{l:?}");
    }

    /// Beyond the horizon is below zero.
    #[test]
    fn beyond_the_horizon_is_below_zero() {
        assert!(look(HOME, at(0.0, 450.0), CRUISE_M).elevation_deg < 0.0);
    }

    /// East and north on the flat plane agree with the sphere's distance
    /// and bearing, and `look_at` with `look`.
    #[test]
    fn the_flat_plane_and_the_sphere_agree_nearby() {
        let place = at(300.0, 80.0);
        let (e, n) = east_north(HOME, place);
        assert!((e.hypot(n) - 80.0).abs() < 1e-6);
        let a = look(HOME, place, CRUISE_M);
        let b = look_at(e, n, CRUISE_M);
        assert!((a.bearing_deg - b.bearing_deg).abs() < 1e-6);
        assert!((a.elevation_deg - b.elevation_deg).abs() < 1e-6);
    }

    /// 10 km west, flying east at 360 knots, passes 3 km north of you in
    /// about 54 seconds.
    #[test]
    fn a_course_toward_you_comes_closest_ahead() {
        let c = closest(-10.0, 3.0, 90.0, 360.0);
        assert!((c.in_s - 54.0).abs() < 0.1, "{c:?}");
        assert!((c.distance_km - 3.0).abs() < 1e-9);
        let (e, n) = ahead(-10.0, 3.0, 90.0, 360.0, c.in_s);
        assert!(e.abs() < 1e-9 && (n - 3.0).abs() < 1e-9);
    }

    /// Flying away, the closest point is already behind.
    #[test]
    fn a_course_away_from_you_came_closest_in_the_past() {
        assert!(closest(10.0, 0.0, 90.0, 400.0).in_s < 0.0);
    }

    /// Standing still, the closest point is where it is, now.
    #[test]
    fn standing_still_the_closest_point_is_now() {
        let c = closest(3.0, 4.0, 0.0, 0.0);
        assert_eq!((c.in_s, c.distance_km), (0.0, 5.0));
    }
}
