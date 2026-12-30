// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Castaway: what a radio that knows nothing has worked out from Iridium's
//! ring calls, each answer with how far off it may be, or the reason there is
//! none yet.
//!
//! **The place is the listener's own**, so the snapshot, which a client may
//! keep and pass on, says only that there is one. [`Night`] has it, on a
//! route of its own.

use std::time::Instant;

use serde::Serialize;

use super::pager::Feed;
use super::{Clock, Group, Reading};
use crate::engine::testimony::{Staleness, Testimony};
use crate::geo::ellipsoid::Watcher;
use crate::signal::castaway::sky::Facing;
use crate::signal::castaway::{Place, Where, PASSES, RING_CHANNEL_HZ};
use crate::state::castaway::{Answer, Readiness};
use crate::state::{CastawayState, SdrMetrics};

/// Iridium's satellites in service.
pub const FLEET: usize = 66;
/// Why there is never a time.
pub const NO_TIME: &str = "the ring channel carries no time, and this computer's was not asked";
/// The ways of [`Night::ways`].
pub const WAY_NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

/// The receiver's summary, for the snapshot. It holds no place.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Castaway {
    /// `waiting`, `listening`, `beside_the_channel` or `too_slow`.
    pub readiness: &'static str,
    /// What to do about it, in words, when it is not listening.
    pub readiness_detail: Option<String>,
    /// Seconds listened, of the calls held.
    pub listened_s: f64,
    /// Ring calls held: two days' at most.
    pub calls: u64,
    /// Whether a place has been worked out.
    pub placed: bool,
    pub feed: Feed,
}

/// All that has been worked out, for its own route and for the screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Night {
    /// Seconds listened, of the calls held.
    pub listened_s: f64,
    /// Ring calls held: two days' at most.
    pub calls: u64,
    /// Separate passes heard, of all satellites.
    pub passes: usize,
    /// Seconds since the answers below were worked out.
    pub answered_ago_s: Reading<f64>,
    /// What was heard before was dropped: the computer had slept, or its
    /// clock was set.
    pub clock_jumped: bool,
    /// Always absent: the channel does not say.
    pub time: Reading<f64>,
    /// Where the radio is.
    pub place: Reading<Spot>,
    /// Before there is a place: the ground under a beam that was heard.
    pub under: Reading<Under>,
    /// How far off the radio's own frequency is.
    pub crystal: Reading<Crystal>,
    /// Which way the aerial sees.
    pub window: Reading<Window>,
    /// How much is heard each way, north first and round by east. What stands
    /// in the way is not known.
    pub ways: Reading<Vec<Way>>,
    /// Satellites with an orbit worked out, of 66.
    pub satellites_known: usize,
    /// Those of them over the horizon now, highest first.
    pub overhead: Reading<Vec<Up>>,
    /// Those of them that come up next, soonest first.
    pub next: Reading<Vec<Rising>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Spot {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    /// How far off it may be. Never said to be under 2 km.
    pub within_km: f64,
    /// What the calls' pitch still differs by, rms.
    pub residual_hz: f64,
    /// Calls it is from.
    pub calls: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Under {
    pub satellite: u8,
    pub beam: u8,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub within_km: f64,
}

/// The radio's frequency error, taking the satellites' for none.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Crystal {
    /// Over the last hour it was heard in. Above zero, what is received reads
    /// too high.
    pub ppm: f64,
    /// The same at the ring channel.
    pub hz: f64,
    /// Hour by hour, oldest first.
    pub hours: Vec<CrystalHour>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CrystalHour {
    /// Seconds ago.
    pub ago_s: f64,
    pub ppm: f64,
    pub calls: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Window {
    /// `towards` one way, or `all_round`.
    pub faces: &'static str,
    /// Degrees clockwise from true north, when it faces one way.
    pub bearing_deg: Option<f64>,
    pub within_deg: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Way {
    /// `N`, `NE`, and so on.
    pub way: &'static str,
    /// The share of the time a satellite 9 to 60 degrees up there was heard.
    pub share: Reading<f64>,
    /// How high one must be to be heard half of the time.
    pub half_from_deg: Reading<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Up {
    pub satellite: u8,
    /// Degrees clockwise from true north.
    pub bearing_deg: f64,
    pub elevation_deg: f64,
    pub range_km: f64,
    /// Since its last call.
    pub heard_ago_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rising {
    pub satellite: u8,
    pub in_s: f64,
    /// Where it comes up, degrees clockwise from true north.
    pub bearing_deg: f64,
    /// How high it will get.
    pub top_deg: f64,
}

/// The name of a readiness, and what to do about it.
pub fn readiness(r: Readiness) -> (&'static str, Option<String>) {
    match r {
        Readiness::Idle => ("waiting", None),
        Readiness::Listening => ("listening", None),
        Readiness::Beside { centre_hz, .. } => (
            "beside_the_channel",
            Some(format!(
                "tuned to {:.3} MHz, and the ring calls are at 1626.271",
                centre_hz as f64 / 1e6
            )),
        ),
        Readiness::TooSlow { rate_hz } => (
            "too_slow",
            Some(format!(
                "the radio runs at {:.3} MS/s, and this needs 1",
                rate_hz / 1e6
            )),
        ),
    }
}

/// The place worked out, when there is one.
pub fn placed(c: &CastawayState) -> Option<(&Answer, &Place)> {
    let a = c.answer.as_deref()?;
    match &a.solution.place {
        Where::Found(p) => Some((a, p)),
        _ => None,
    }
}

pub fn castaway(m: &SdrMetrics, clock: Clock) -> Group<Castaway> {
    let c = &m.castaway;
    let (name, detail) = readiness(c.readiness);
    group(
        m,
        clock,
        Castaway {
            readiness: name,
            readiness_detail: detail,
            listened_s: c.listened_s,
            calls: c.calls,
            placed: placed(c).is_some(),
            feed: Feed::of(&c.feed),
        },
    )
}

fn group<T>(m: &SdrMetrics, clock: Clock, readings: T) -> Group<T> {
    let at = m.castaway.feed.last_block.map(|at| clock.unix_ms_of(at));
    Group {
        testimony: Testimony::resolve(m, Staleness::NotStreaming, None, at),
        readings,
    }
}

pub fn night(m: &SdrMetrics, clock: Clock) -> Group<Night> {
    group(m, clock, of(&m.castaway, clock.now))
}

/// Why there is no place, in words.
fn no_place(c: &CastawayState) -> String {
    let passes = c.answer.as_ref().map_or(0, |a| a.solution.passes);
    if c.calls == 0 {
        "no ring call heard yet".into()
    } else if passes < PASSES {
        format!("{passes} of the {PASSES} passes it takes")
    } else {
        "no one place fits these calls: if the radio was moved, forget them and begin again".into()
    }
}

/// The night as of `now`.
pub fn of(c: &CastawayState, now: Instant) -> Night {
    let t = c.time(now).unwrap_or(0.0);
    let answer = c.answer.as_deref();
    let found = placed(c);
    let why = || no_place(c);
    let sky = found.and_then(|(a, _)| a.solution.sky.as_ref());
    let window = match sky.map(|s| s.facing()) {
        None => Reading::Absent(why()),
        Some(Facing::Early(n)) => Reading::Absent(format!(
            "satellites have flown past {n} of the 36 bearings it takes"
        )),
        Some(Facing::AllRound) => Reading::Value(Window {
            faces: "all_round",
            bearing_deg: None,
            within_deg: None,
        }),
        Some(Facing::Towards {
            bearing_deg,
            within_deg,
        }) => Reading::Value(Window {
            faces: "towards",
            bearing_deg: Some(bearing_deg),
            within_deg: Some(within_deg),
        }),
    };
    let ways = sky.map(|s| {
        std::iter::zip(WAY_NAMES, s.ways())
            .map(|(way, w)| Way {
                way,
                share: Reading::of(w.share, || "too little has flown there".into()),
                half_from_deg: Reading::of(w.half_from_deg, || {
                    if w.share.is_some() {
                        "not half of the time at any height three passes crossed".into()
                    } else {
                        "too little has flown there".into()
                    }
                }),
            })
            .collect()
    });
    let overhead = found.map(|(a, p)| {
        let watcher = Watcher::new(p.at);
        let mut up: Vec<Up> = a
            .solution
            .orbits
            .iter()
            .filter_map(|(n, orbit)| {
                let seen = watcher.look(orbit.at(t));
                let heard = c.last_heard.get(n)?;
                (seen.elevation_deg > 0.0).then_some(Up {
                    satellite: *n,
                    bearing_deg: seen.bearing_deg,
                    elevation_deg: seen.elevation_deg,
                    range_km: seen.range_km,
                    heard_ago_s: (t - heard).max(0.0),
                })
            })
            .collect();
        up.sort_by(|a, b| b.elevation_deg.total_cmp(&a.elevation_deg));
        up
    });
    let next = found.map(|(a, _)| {
        a.rises
            .iter()
            .filter(|r| r.t > t)
            .map(|r| Rising {
                satellite: r.satellite,
                in_s: r.t - t,
                bearing_deg: r.bearing_deg,
                top_deg: r.top_deg,
            })
            .collect()
    });
    Night {
        listened_s: c.listened_s,
        calls: c.calls,
        passes: answer.map_or(0, |a| a.solution.passes),
        answered_ago_s: Reading::of(answer.map(|a| (t - a.t).max(0.0)), || {
            "nothing worked out yet".into()
        }),
        clock_jumped: c.jumped,
        time: Reading::Absent(NO_TIME.into()),
        place: Reading::of(
            found.map(|(_, p)| Spot {
                latitude_deg: p.at.0,
                longitude_deg: p.at.1,
                within_km: p.within_km,
                residual_hz: p.residual_hz,
                calls: p.calls,
            }),
            why,
        ),
        under: match answer.map(|a| &a.solution.place) {
            Some(Where::Under {
                satellite,
                beam,
                at,
                within_km,
            }) => Reading::Value(Under {
                satellite: *satellite,
                beam: *beam,
                latitude_deg: at.0,
                longitude_deg: at.1,
                within_km: *within_km,
            }),
            Some(Where::Found(_)) => Reading::Absent("there is a place".into()),
            _ => Reading::Absent("no call has named a place on the ground".into()),
        },
        crystal: Reading::of(
            found.and_then(|(_, p)| {
                let last = p.crystal.last()?;
                Some(Crystal {
                    ppm: last.ppm,
                    hz: last.ppm * 1e-6 * RING_CHANNEL_HZ,
                    hours: p
                        .crystal
                        .iter()
                        .map(|h| CrystalHour {
                            ago_s: (t - h.t).max(0.0),
                            ppm: h.ppm,
                            calls: h.calls,
                        })
                        .collect(),
                })
            }),
            why,
        ),
        window,
        ways: Reading::of(ways, why),
        satellites_known: answer.map_or(0, |a| a.solution.orbits.len()),
        overhead: Reading::of(overhead, why),
        next: Reading::of(next, why),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::signal::castaway::testing::{Fleet, Listener};
    use crate::signal::castaway::{solve, Span};

    /// A state whose last answer is from `hours` of a made-up night, read at
    /// its end.
    fn after(hours: f64) -> (CastawayState, Instant) {
        let fleet = Fleet::new(6);
        let l = Listener {
            fleet: &fleet,
            place: (47.497, 19.04),
            crystal: |_| 1.5,
            open: |_, _| 0.5,
            seed: 4,
        };
        let to = hours * 3600.0;
        let calls = l.calls(0.0, to);
        let solution = solve(&calls, &[Span { from: 0.0, to }]);
        let origin = Instant::now();
        let c = CastawayState {
            origin: Some(origin),
            calls: calls.len() as u64,
            listened_s: to,
            last_heard: calls.iter().map(|c| (c.satellite, c.t)).collect(),
            answer: Some(Arc::new(Answer {
                solution,
                t: to,
                took_s: 0.1,
                rises: Vec::new(),
            })),
            ..CastawayState::default()
        };
        (c, origin + Duration::from_secs_f64(to))
    }

    #[test]
    fn with_nothing_heard_every_answer_says_why_it_is_absent() {
        let n = of(&CastawayState::default(), Instant::now());
        assert_eq!(n.time.absent(), Some(NO_TIME));
        for why in [
            n.place.absent(),
            n.crystal.absent(),
            n.window.absent(),
            n.ways.absent(),
            n.overhead.absent(),
            n.next.absent(),
        ] {
            assert_eq!(why, Some("no ring call heard yet"));
        }
        assert!(n.under.absent().is_some() && n.answered_ago_s.absent().is_some());
    }

    #[test]
    fn three_hours_give_every_answer_but_the_time() {
        let (c, now) = after(3.0);
        let n = of(&c, now);
        let place = n.place.value().unwrap();
        assert!((place.latitude_deg - 47.497).abs() < 0.05, "{place:?}");
        assert!((n.crystal.value().unwrap().ppm - 1.5).abs() < 0.1);
        assert_eq!(n.window.value().unwrap().faces, "all_round");
        assert_eq!(n.ways.value().unwrap().len(), 8);
        assert_eq!(n.time.absent(), Some(NO_TIME));
        // Only satellites with an orbit, and only those over the horizon.
        let up = n.overhead.value().unwrap();
        assert!(!up.is_empty());
        assert!(up.iter().all(|u| u.elevation_deg > 0.0));
        assert!(up
            .windows(2)
            .all(|u| u[0].elevation_deg >= u[1].elevation_deg));
        let orbits = &c.answer.as_ref().unwrap().solution.orbits;
        assert!(up.iter().all(|u| orbits.contains_key(&u.satellite)));
    }

    #[test]
    fn enough_passes_and_no_place_says_the_radio_may_have_moved() {
        let (mut c, now) = after(3.0);
        let mut a = Answer::clone(c.answer.as_ref().unwrap());
        a.solution.place = Where::Unknown;
        a.solution.sky = None;
        c.answer = Some(Arc::new(a));
        let n = of(&c, now);
        assert!(n.place.absent().unwrap().starts_with("no one place fits"));
    }

    /// What a client may keep and pass on says that there is a place, not
    /// where.
    #[test]
    fn the_summary_holds_no_place() {
        let mut m = SdrMetrics::fixture();
        m.castaway = after(3.0).0;
        let json = serde_json::to_string(&castaway(&m, Clock::now())).unwrap();
        assert!(json.contains("\"placed\":true"), "{json}");
        assert!(
            !json.contains("latitude") && !json.contains("47.4"),
            "{json}"
        );
    }
}
