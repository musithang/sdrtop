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
use crate::signal::castaway::sky::{compare, Facing, WAYS};
use crate::signal::castaway::time::{Moved, AGREE};
use crate::signal::castaway::{Place, Where, PASSES, RING_CHANNEL_HZ};
use crate::state::castaway::{Answer, Readiness};
use crate::state::{CastawayState, SdrMetrics};

/// Iridium's satellites in service.
pub const FLEET: usize = 66;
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
    /// What time it is, as the satellites say in their broadcasts.
    pub time: Reading<Time>,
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

/// The satellites' own time. Seconds are of UTC.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Time {
    /// Seconds since 1970, now.
    pub unix_s: f64,
    /// How far off it may be. Never said to be under a tenth of a second:
    /// what the radio holds its samples back by is not known.
    pub within_s: f64,
    /// How far this computer's clock is ahead of it; below zero, behind.
    /// More than a day, and one of the two is wrong.
    pub computer_ahead_s: f64,
    /// Whose broadcast said it last.
    pub satellite: u8,
    pub heard_ago_s: f64,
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

/// The least listening a sky is compared from.
pub const COMPARED_S: f64 = 3.0 * 3600.0;

/// What the shares of one window that never moved differed by at most, over
/// three days: 34 points between pieces of three hours, 10 between pieces of
/// twelve. Other satellites pass each time.
fn doubt(listened_s: f64) -> f64 {
    if listened_s < 12.0 * 3600.0 {
        0.35
    } else {
        0.11
    }
}

/// This sky against one kept before.
#[derive(Clone, Debug, PartialEq)]
pub struct Against {
    /// When the other was kept.
    pub when: String,
    /// The share heard each way, now and then, over what both skies know.
    /// None at all when one is of under [`COMPARED_S`].
    pub ways: [Option<(f64, f64)>; WAYS],
    /// What a share may differ by though nothing changed.
    pub doubt: f64,
    /// Which way the other faced, and how far off that may be.
    pub window: Option<(f64, f64)>,
    pub turned: Turned,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turned {
    /// One of the two faces no one way.
    Unknown,
    /// No further than the two are unsure of.
    Unsure,
    /// Degrees clockwise.
    By(f64),
}

/// The comparison asked for, once there is a sky to compare.
pub fn against(c: &CastawayState) -> Option<Against> {
    let kept = c.view.against.as_ref()?;
    let (a, _) = placed(c)?;
    let strips = a.strips.as_ref()?;
    let turned = match (a.facing, kept.window) {
        (
            Some(Facing::Towards {
                bearing_deg,
                within_deg,
            }),
            Some((then, within)),
        ) => {
            let by = (bearing_deg - then + 180.0).rem_euclid(360.0) - 180.0;
            if by.abs() > within_deg.hypot(within) {
                Turned::By(by)
            } else {
                Turned::Unsure
            }
        }
        _ => Turned::Unknown,
    };
    let shorter = c.listened_s.min(kept.listened_s);
    Some(Against {
        when: kept.when.clone(),
        ways: if shorter < COMPARED_S {
            [None; WAYS]
        } else {
            compare(strips, &kept.strips)
        },
        doubt: doubt(shorter),
        window: kept.window,
        turned,
    })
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

pub(super) fn group<T>(m: &SdrMetrics, clock: Clock, readings: T) -> Group<T> {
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
pub(super) fn no_place(c: &CastawayState) -> String {
    let passes = c.answer.as_ref().map_or(0, |a| a.solution.passes);
    if c.calls == 0 {
        "no ring call heard yet".into()
    } else if passes < PASSES {
        format!("{passes} of the {PASSES} passes it takes")
    } else {
        "no one place fits these calls: if the radio was moved, forget them and begin again".into()
    }
}

/// What the time may drift by once it is no longer heard, seconds a second:
/// it is carried on by this computer's crystal.
const DRIFT: f64 = 5e-5;
/// Under this rate hardly any sub-band fits beside the ring channel.
const WIDE_HZ: f64 = 2e6;

/// The satellites' time at `t` of the night's clock.
fn time(c: &CastawayState, t: f64) -> Reading<Time> {
    let s = &c.telling;
    let clock = match s.clock {
        Some(Ok(clock)) => clock,
        Some(Err(Moved)) => {
            return Reading::Absent(
                "the satellites count from a zero that is newer than this program, so their \
                 count is no date to it"
                    .into(),
            )
        }
        None => return Reading::Absent(no_time(c)),
    };
    let ago = (t - clock.last).max(0.0);
    Reading::of(
        s.wall_off_s.map(|wall| Time {
            unix_s: clock.zero + t,
            within_s: clock.within_s + DRIFT * ago,
            computer_ahead_s: wall - clock.zero,
            satellite: clock.satellite,
            heard_ago_s: ago,
        }),
        || "nothing has come from the radio yet".into(),
    )
}

/// Why there is no time yet, in words.
fn no_time(c: &CastawayState) -> String {
    let s = &c.telling;
    if s.named == 0 {
        return "no ring call heard yet".into();
    }
    if s.in_reach == 0 {
        let hint = if s.rate_hz < WIDE_HZ {
            "; at 2 MS/s or more it might be"
        } else {
            ""
        };
        return format!(
            "the calls say where their beams tell it, and none of {} was in reach{hint}",
            s.named
        );
    }
    if s.gave_way {
        return "this computer is busy enough with the ring calls".into();
    }
    match (s.broadcasts, s.times) {
        (0, _) => format!(
            "{} of {} calls said it is told within reach; no broadcast read yet",
            s.in_reach, s.named
        ),
        (n, 0) => format!("{n} broadcasts read, and none of them told it"),
        (_, n) if n < AGREE => format!("told {n} times, and it takes {AGREE} that agree"),
        (_, n) => format!("told {n} times, and no {AGREE} of them agree"),
    }
}

/// The night as of `now`.
pub fn of(c: &CastawayState, now: Instant) -> Night {
    let t = c.time(now).unwrap_or(0.0);
    let answer = c.answer.as_deref();
    let found = placed(c);
    let why = || no_place(c);
    let window = match found.and_then(|(a, _)| a.facing) {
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
    let ways = found.and_then(|(a, _)| a.ways).map(|ways| {
        std::iter::zip(WAY_NAMES, ways)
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
        time: time(c, t),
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
    use crate::signal::castaway::time;
    use crate::signal::castaway::worker::testing::night;
    use crate::signal::castaway::Span;
    use crate::state::castaway::Telling;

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
        let c = night(&l.calls(0.0, to), &[Span { from: 0.0, to }], &[to]);
        let origin = c.origin.unwrap();
        (c, origin + Duration::from_secs_f64(to))
    }

    #[test]
    fn with_nothing_heard_every_answer_says_why_it_is_absent() {
        let n = of(&CastawayState::default(), Instant::now());
        for why in [
            n.time.absent(),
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
    fn three_hours_of_calls_give_every_answer_but_the_time() {
        let (c, now) = after(3.0);
        let n = of(&c, now);
        let place = n.place.value().unwrap();
        assert!((place.latitude_deg - 47.497).abs() < 0.05, "{place:?}");
        assert!((n.crystal.value().unwrap().ppm - 1.5).abs() < 0.1);
        assert_eq!(n.window.value().unwrap().faces, "all_round");
        assert_eq!(n.ways.value().unwrap().len(), 8);
        assert!(n.time.absent().is_some());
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
    fn the_time_runs_on_and_grows_less_sure() {
        let (mut c, now) = after(1.0);
        c.telling.wall_off_s = Some(1.8e9 - 0.4);
        c.telling.clock = Some(Ok(time::Clock {
            zero: 1.8e9,
            within_s: 0.1,
            last: 3588.0,
            satellite: 46,
            frames: 3,
        }));
        let t = *of(&c, now).time.value().unwrap();
        assert!((t.unix_s - 1.8e9 - 3600.0).abs() < 1e-3, "{t:?}");
        assert!((t.computer_ahead_s + 0.4).abs() < 1e-3);
        assert!((t.heard_ago_s - 12.0).abs() < 1e-3 && t.satellite == 46);
        let later = of(&c, now + Duration::from_secs(3600));
        let later = later.time.value().unwrap();
        assert!((later.unix_s - t.unix_s - 3600.0).abs() < 1e-3);
        assert!(later.within_s > 0.25, "{later:?}");
    }

    #[test]
    fn every_way_to_have_no_time_says_which_it_is() {
        let mut c = CastawayState::default();
        let mut why = |s: Telling| {
            c.telling = s;
            let n = of(&c, Instant::now());
            n.time.absent().expect("no time").to_string()
        };
        let mut s = Telling {
            named: 6,
            rate_hz: 1e6,
            ..Telling::default()
        };
        assert!(why(s).contains("none of 6 was in reach; at 2 MS/s"));
        s.rate_hz = 2.4e6;
        assert!(why(s).ends_with("in reach"));
        s.in_reach = 2;
        assert!(why(s).contains("2 of 6 calls"));
        s.broadcasts = 4;
        assert!(why(s).contains("none of them told it"));
        s.times = 2;
        assert!(why(s).contains("told 2 times, and it takes 3"));
        s.times = 5;
        assert!(why(s).contains("no 3 of them agree"));
        s.gave_way = true;
        assert!(why(s).contains("busy"));
        s.clock = Some(Err(Moved));
        assert!(why(s).contains("newer than this program"));
    }

    #[test]
    fn enough_passes_and_no_place_says_the_radio_may_have_moved() {
        let (mut c, now) = after(3.0);
        let mut a = Answer::clone(c.answer.as_ref().unwrap());
        a.solution.place = Where::Unknown;
        a.solution.sky = None;
        (a.facing, a.ways) = (None, None);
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
