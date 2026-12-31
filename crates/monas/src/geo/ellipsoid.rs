// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The Earth as it is, flattened (WGS 84), for what a sphere is too coarse
//! for: a place worked out to kilometres from satellites.
//!
//! Points are kilometres from the Earth's centre, turning with it: towards
//! 0 E on the equator, 90 E on the equator, and the north pole.
//!
//! **Two latitudes.** A map's is the angle of the vertical to the equator's
//! plane. The one seen from the centre is up to 0.19 degrees less, 21 km on
//! the ground, and a satellite that gives its position in kilometres from the
//! centre gives that one.

/// The equator's radius.
const A_KM: f64 = 6378.137;
/// The square of the eccentricity.
const E2: f64 = 0.006_694_379_990_14;

pub type Km = [f64; 3];

pub(crate) fn dot(a: Km, b: Km) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn less(a: Km, b: Km) -> Km {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: Km, b: Km) -> Km {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn length(a: Km) -> f64 {
    dot(a, a).sqrt()
}

/// The point at a map's latitude and longitude, `height_km` up.
pub fn point(place: (f64, f64), height_km: f64) -> Km {
    let (sp, cp) = place.0.to_radians().sin_cos();
    let (sl, cl) = place.1.to_radians().sin_cos();
    let n = A_KM / (1.0 - E2 * sp * sp).sqrt();
    [
        (n + height_km) * cp * cl,
        (n + height_km) * cp * sl,
        (n * (1.0 - E2) + height_km) * sp,
    ]
}

/// The map's latitude and longitude under a point near the ground.
pub fn place(p: Km) -> (f64, f64) {
    let across = p[0].hypot(p[1]);
    let mut lat = p[2].atan2(across * (1.0 - E2));
    for _ in 0..4 {
        let s = lat.sin();
        let n = A_KM / (1.0 - E2 * s * s).sqrt();
        lat = (p[2] + E2 * n * s).atan2(across);
    }
    (lat.to_degrees(), p[1].atan2(p[0]).to_degrees())
}

/// Where a point is seen from a place on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Degrees clockwise from true north, 0 to 360.
    pub bearing_deg: f64,
    /// Degrees over the horizon.
    pub elevation_deg: f64,
    /// In a straight line.
    pub range_km: f64,
}

/// A place to look from, with its directions worked out once.
#[derive(Clone, Copy, Debug)]
pub struct Watcher {
    at: Km,
    up: Km,
    east: Km,
    north: Km,
}

impl Watcher {
    pub fn new(place: (f64, f64)) -> Self {
        let (sp, cp) = place.0.to_radians().sin_cos();
        let (sl, cl) = place.1.to_radians().sin_cos();
        Self {
            at: point(place, 0.0),
            up: [cp * cl, cp * sl, sp],
            east: [-sl, cl, 0.0],
            north: [-sp * cl, -sp * sl, cp],
        }
    }

    pub fn look(&self, p: Km) -> Seen {
        let d = less(p, self.at);
        let range_km = length(d);
        let (e, n) = (dot(d, self.east), dot(d, self.north));
        Seen {
            bearing_deg: e.atan2(n).to_degrees().rem_euclid(360.0),
            elevation_deg: (dot(d, self.up) / range_km)
                .clamp(-1.0, 1.0)
                .asin()
                .to_degrees(),
            range_km,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_comes_back_from_its_point() {
        for want in [
            (47.497, 19.04),
            (-33.9, -179.99),
            (0.0, 180.0),
            (89.0, 12.0),
        ] {
            let got = place(point(want, 0.1));
            assert!((got.0 - want.0).abs() < 1e-7 && (got.1 - want.1).abs() < 1e-7);
        }
    }

    /// The error that put a first solution 21 km off.
    #[test]
    fn the_latitude_from_the_centre_is_21_km_short_at_mid_latitudes() {
        let p = point((47.497, 19.04), 0.0);
        let from_centre = p[2].atan2(p[0].hypot(p[1])).to_degrees();
        let km = (47.497 - from_centre) * 111.2;
        assert!((21.0..21.7).contains(&km), "{km}");
    }

    #[test]
    fn a_thing_overhead_and_things_beside_are_seen_where_they_are() {
        let w = Watcher::new((47.0, 19.0));
        let over = w.look(point((47.0, 19.0), 780.0));
        assert!(over.elevation_deg > 89.99 && (over.range_km - 780.0).abs() < 1e-6);
        let north = w.look(point((50.0, 19.0), 780.0));
        assert!(north.bearing_deg < 0.01 || north.bearing_deg > 359.99);
        let west = w.look(point((47.0, 10.0), 780.0));
        assert!((265.0..285.0).contains(&west.bearing_deg), "{west:?}");
        assert!(w.look(point((-47.0, -161.0), 780.0)).elevation_deg < -80.0);
    }
}
