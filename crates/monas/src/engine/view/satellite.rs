// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! One Iridium satellite, followed: the pass it is on or was last on, what
//! had been said of that pass beforehand, the beams it was heard in, and when
//! it comes again.
//!
//! **What it says is what it says to everybody.** Whom a ring call calls is
//! never read, and is not counted either.
//!
//! **Its way across the sky gives the listener's place away**, so this is on
//! a route of its own, as the night is, and not in the snapshot.

use std::time::Instant;

use serde::Serialize;

use super::castaway::{group, no_place, placed};
use super::{Clock, Group, Reading};
use crate::geo::ellipsoid::{dot, length, less, place, point, Km, Watcher};
use crate::signal::castaway::forecast::{late, Flight, AHEAD_S};
use crate::signal::castaway::{beams, Call, Forecast, Orbit, Place, Position};
use crate::state::{CastawayState, SdrMetrics};

/// The largest number a satellite can have.
pub const NUMBER_MAX: u8 = 127;

/// One satellite, as far as it is known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Satellite {
    /// Iridium's own number for it, 0 to 127. Not its name in any catalogue.
    pub satellite: u8,
    /// Seconds since its last call.
    pub heard_ago_s: Reading<f64>,
    /// Where it is now, by its orbit. Absent under the horizon.
    pub now: Reading<Now>,
    /// The pass it is on, or the last one it was heard on.
    pub pass: Reading<Passing>,
    /// What was said of that pass before it began.
    pub foretold: Reading<Foretold>,
    /// How much later than that it came.
    pub late: Reading<Lateness>,
    /// The beam it was last heard in, on that pass. Not the beam you are
    /// under: strong ones come in from their sides.
    pub last_beam: Reading<HeardBeam>,
    /// Where the 48 beams lie under a satellite, those known so far. All of
    /// them carry the same.
    pub beams: Reading<Vec<Beam>>,
    /// Where you lie among them, while it is up.
    pub you: Reading<UnderIt>,
    /// Its passes before that one, newest first.
    pub earlier: Reading<Vec<Earlier>>,
    /// When it comes up again.
    pub next: Reading<Next>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Now {
    /// Degrees clockwise from true north.
    pub bearing_deg: f64,
    pub elevation_deg: f64,
    /// In a straight line.
    pub range_km: f64,
    /// Kilometres a second it comes nearer by; under zero, it goes.
    pub coming_km_s: f64,
    /// The ground under it, and how high over that it is.
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub height_km: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Passing {
    /// Seconds since it rose.
    pub rose_ago_s: f64,
    /// Seconds until it sets; under zero, it has set.
    pub sets_in_s: f64,
    /// Seconds until it is highest; under zero, it has been.
    pub highest_in_s: f64,
    pub highest_deg: f64,
    /// Which way that is, degrees clockwise from true north.
    pub highest_at_deg: f64,
    /// How near it comes, in a straight line.
    pub nearest_km: f64,
    /// Its calls that were heard, by time.
    pub calls: Vec<CallSaid>,
    /// Its bursts that were found and could not be read, by time. They are
    /// taken for its own by when they came and at what pitch.
    pub unread: Vec<Found>,
    /// Stretches of it the radio was not listening through: silence there
    /// says nothing.
    pub not_listening: Vec<Gap>,
}

/// One call, what it said to everybody.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CallSaid {
    pub ago_s: f64,
    /// Hertz over the ring channel, as the radio read it: the satellite's
    /// motion and the radio's own error.
    pub offset_hz: f64,
    /// Hertz over what was foretold for that moment, where something was.
    pub off_foretold_hz: Option<f64>,
    /// The beam. A call gives either that and the ground under it, or the
    /// satellite's own place and height.
    pub beam: Option<u8>,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub height_km: Option<f64>,
    /// A symbol's energy over the noise in one hertz.
    pub level_db: Option<f32>,
    /// Seconds until this beam is called again, as it says.
    pub again_in_s: Option<f64>,
    /// The slot and the sub-band of the beam's broadcast channel.
    pub broadcast_slot: Option<u8>,
    pub broadcast_sub_band: Option<u8>,
}

/// A burst that could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Found {
    pub ago_s: f64,
    /// Hertz over the ring channel, as the radio read it.
    pub offset_hz: f64,
    /// A symbol's energy over the noise in one hertz.
    pub level_db: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Gap {
    pub from_ago_s: f64,
    pub to_ago_s: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Foretold {
    /// How long before it rose that was said.
    pub made_before_s: f64,
    /// By time.
    pub points: Vec<Foreseen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Foreseen {
    /// Seconds from now; under zero, that long ago.
    pub in_s: f64,
    pub offset_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Lateness {
    /// Seconds later than foretold; under zero, earlier.
    pub by_s: f64,
    pub within_s: f64,
    /// Hertz every call read higher than foretold: the crystal has moved.
    pub crystal_moved_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct HeardBeam {
    pub beam: u8,
    pub ago_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Beam {
    pub beam: u8,
    /// Its middle on the ground, from the point under the satellite: the way
    /// it flies among the stars, and to the right of that.
    pub ahead_km: f64,
    pub right_km: f64,
    /// Calls it is from.
    pub calls: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct UnderIt {
    pub ahead_km: f64,
    pub right_km: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Earlier {
    /// Seconds since it began, or since listening to it did.
    pub ago_s: f64,
    /// How high it got while the radio listened.
    pub highest_deg: f64,
    /// Which way that was.
    pub highest_at_deg: f64,
    /// The share of the time it was heard, 0 to 1.
    pub heard: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Next {
    pub in_s: f64,
    pub lasts_s: f64,
    /// Where it comes up, degrees clockwise from true north.
    pub rises_at_deg: f64,
    pub highest_deg: f64,
    pub highest_at_deg: f64,
}

/// Satellite `n`, for its own route.
pub fn satellite(m: &SdrMetrics, n: u8, clock: Clock) -> Group<Satellite> {
    group(m, clock, of(&m.castaway, n, clock.now))
}

/// The pass to show at `t`: the one it is on, else the last it was heard on.
fn shown(c: &CastawayState, n: u8, orbit: &Orbit, watcher: &Watcher, t: f64) -> Option<Flight> {
    Flight::at(orbit, watcher, t).or_else(|| Flight::at(orbit, watcher, *c.last_heard.get(&n)?))
}

fn said(c: &Call, beforehand: Option<&Forecast>, t: f64) -> CallSaid {
    let at = place(c.km);
    let own = c.position == Position::Satellite;
    CallSaid {
        ago_s: (t - c.t).max(0.0),
        offset_hz: c.offset_hz,
        off_foretold_hz: beforehand
            .and_then(|f| f.offset_hz(c.t))
            .map(|hz| c.offset_hz - hz),
        beam: (!own).then_some(c.beam),
        latitude_deg: at.0,
        longitude_deg: at.1,
        height_km: own.then(|| height(c.km)),
        level_db: c.level_db,
        again_in_s: c.beacon.map(|b| b.again_in_s()),
        broadcast_slot: c.beacon.map(|b| b.slot),
        broadcast_sub_band: c.beacon.map(|b| b.sub_band),
    }
}

fn height(km: Km) -> f64 {
    length(less(km, point(place(km), 0.0)))
}

/// The parts of `from` to `to` that no span covers.
fn silent(c: &CastawayState, from: f64, to: f64, t: f64) -> Vec<Gap> {
    let mut out = Vec::new();
    let mut at = from;
    let spans = c.spans.iter().filter(|s| s.to > from && s.from < to);
    for (begins, ends) in spans.map(|s| (s.from, s.to)).chain([(to, to)]) {
        // A block is a moment behind the clock.
        if begins - at > 1.0 {
            out.push(Gap {
                from_ago_s: t - at,
                to_ago_s: t - begins,
            });
        }
        at = at.max(ends);
    }
    out
}

fn foretold(f: &Forecast, t: f64) -> Foretold {
    Foretold {
        made_before_s: f.flight.rise - f.made,
        points: f
            .points()
            .map(|(at, offset_hz)| Foreseen {
                in_s: at - t,
                offset_hz,
            })
            .collect(),
    }
}

/// Satellite `n` as of `now`.
pub fn of(c: &CastawayState, n: u8, now: Instant) -> Satellite {
    let t = c.time(now).unwrap_or(0.0);
    let heard = c.last_heard.get(&n);
    let found = placed(c);
    let orbit = c.answer.as_ref().and_then(|a| a.solution.orbits.get(&n));
    // What is missing first: a call of it, its orbit, a place to see it from.
    let why = || {
        if heard.is_none() {
            "this satellite has not been heard".into()
        } else if orbit.is_none() {
            "too few of its calls to know its orbit".into()
        } else {
            no_place(c)
        }
    };
    let seen: Option<(&Place, &Orbit, Watcher)> = found
        .zip(orbit)
        .map(|((_, p), o)| (p, o, Watcher::new(p.at)));
    let on = |t: f64| {
        let (_, orbit, watcher) = seen.as_ref()?;
        Some(watcher.look(orbit.at(t)))
    };
    let up = on(t).filter(|s| s.elevation_deg > 0.0);
    let pass = seen
        .as_ref()
        .and_then(|(_, orbit, watcher)| shown(c, n, orbit, watcher, t));
    let calls: Vec<Call> = pass
        .zip(c.passes.get(&n))
        .map(|(p, calls)| {
            calls
                .iter()
                // The edges are the orbit's, and a call may lie a little out.
                .filter(|c| (p.rise - 60.0..=p.set + 60.0).contains(&c.t))
                .copied()
                .collect()
        })
        .unwrap_or_default();
    let forecasts = c.foretold.get(&n).map_or(&[][..], Vec::as_slice);
    let beforehand = pass.and_then(|p| {
        forecasts
            .iter()
            .find(|f| f.flight.rise < p.set && f.flight.set > p.rise && f.made < p.rise)
    });
    let not_said = || {
        if pass.is_none() {
            why()
        } else {
            "too little was known of it before this pass; the next one is foretold".into()
        }
    };
    Satellite {
        satellite: n,
        heard_ago_s: Reading::of(heard.map(|h| (t - h).max(0.0)), why),
        now: match (seen.as_ref(), up) {
            (Some((p, orbit, _)), Some(s)) => {
                let at = orbit.at(t);
                let d = less(at, point(p.at, 0.0));
                let under = place(at);
                Reading::Value(Now {
                    bearing_deg: s.bearing_deg,
                    elevation_deg: s.elevation_deg,
                    range_km: s.range_km,
                    coming_km_s: -dot(d, orbit.velocity(t)) / s.range_km,
                    latitude_deg: under.0,
                    longitude_deg: under.1,
                    height_km: height(at),
                })
            }
            (Some(_), None) => Reading::Absent("under the horizon".into()),
            _ => Reading::Absent(why()),
        },
        pass: Reading::of(
            pass.map(|p| Passing {
                rose_ago_s: t - p.rise,
                sets_in_s: p.set - t,
                highest_in_s: p.top - t,
                highest_deg: p.highest.elevation_deg,
                highest_at_deg: p.highest.bearing_deg,
                nearest_km: p.highest.range_km,
                calls: calls
                    .iter()
                    .map(|c| said(c, beforehand.map(|f| &**f), t))
                    .collect(),
                unread: c
                    .answer
                    .as_ref()
                    .and_then(|a| a.solution.words.get(&n))
                    .map_or(&[][..], Vec::as_slice)
                    .iter()
                    .filter(|w| (p.rise - 60.0..=p.set + 60.0).contains(&w.t))
                    .map(|w| Found {
                        ago_s: (t - w.t).max(0.0),
                        offset_hz: w.offset_hz,
                        level_db: w.level_db,
                    })
                    .collect(),
                not_listening: silent(c, p.rise, p.set.min(t), t),
            }),
            why,
        ),
        foretold: Reading::of(beforehand.map(|f| foretold(f, t)), not_said),
        late: match beforehand {
            None => Reading::Absent(not_said()),
            Some(f) => Reading::of(
                late(f, &calls).map(|l| Lateness {
                    by_s: l.by_s,
                    within_s: l.within_s,
                    crystal_moved_hz: l.off_hz,
                }),
                || "too little of the pass has been heard to tell".into(),
            ),
        },
        last_beam: Reading::of(
            calls
                .iter()
                .rev()
                .find(|c| c.position == Position::Ground)
                .map(|c| HeardBeam {
                    beam: c.beam,
                    ago_s: (t - c.t).max(0.0),
                }),
            || "no call of this pass has named a beam".into(),
        ),
        beams: {
            let known: Vec<Beam> = c.answer.as_ref().map_or(Vec::new(), |a| {
                (1u8..)
                    .zip(a.solution.beams.0)
                    .filter_map(|(beam, m)| {
                        m.map(|m| Beam {
                            beam,
                            ahead_km: m.ahead_km,
                            right_km: m.right_km,
                            calls: m.calls,
                        })
                    })
                    .collect()
            });
            if known.is_empty() {
                Reading::Absent("no beam has been named three times yet".into())
            } else {
                Reading::Value(known)
            }
        },
        you: match (seen.as_ref(), up) {
            (Some((p, orbit, _)), Some(_)) => {
                let here = point(p.at, 0.0);
                let (ahead_km, right_km) = beams::seen_from(orbit.at(t), orbit.way(t), here);
                Reading::Value(UnderIt { ahead_km, right_km })
            }
            (Some(_), None) => Reading::Absent("under the horizon".into()),
            _ => Reading::Absent(why()),
        },
        earlier: Reading::of(seen.as_ref().map(|_| earlier(c, n, pass.as_ref(), t)), why),
        next: Reading::of(
            forecasts
                .iter()
                .map(|f| f.flight)
                .find(|f| f.rise > t)
                .map(|f| Next {
                    in_s: f.rise - t,
                    lasts_s: f.set - f.rise,
                    rises_at_deg: f.rises_at_deg,
                    highest_deg: f.highest.elevation_deg,
                    highest_at_deg: f.highest.bearing_deg,
                }),
            || match seen {
                Some(_) => format!("not in the next {:.0} hours", AHEAD_S / 3600.0),
                None => why(),
            },
        ),
    }
}

/// The passes of `n` that ended before `shown` began.
fn earlier(c: &CastawayState, n: u8, shown: Option<&Flight>, t: f64) -> Vec<Earlier> {
    let trails = c
        .answer
        .as_ref()
        .and_then(|a| a.solution.sky.as_ref())
        .map_or(&[][..], |s| &s.trails);
    let mut out: Vec<(u32, Earlier, usize, usize)> = Vec::new();
    for trail in trails.iter().filter(|x| x.satellite == n) {
        let Some(first) = trail.points.first() else {
            continue;
        };
        // The orbit moves a little with each answer, and the edges with it.
        if shown.is_some_and(|p| first.t > p.rise - 60.0) {
            continue;
        }
        if out.last().is_none_or(|o| o.0 != trail.pass) {
            let begun = Earlier {
                ago_s: t - first.t,
                highest_deg: 0.0,
                highest_at_deg: 0.0,
                heard: 0.0,
            };
            out.push((trail.pass, begun, 0, 0));
        }
        let Some((_, pass, there, heard)) = out.last_mut() else {
            continue;
        };
        for p in &trail.points {
            *there += 1;
            *heard += usize::from(p.heard);
            if f64::from(p.elevation_deg) > pass.highest_deg {
                pass.highest_deg = p.elevation_deg.into();
                pass.highest_at_deg = p.bearing_deg.into();
            }
        }
        pass.heard = *heard as f64 / *there as f64;
    }
    out.into_iter().rev().map(|o| o.1).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;
    use crate::signal::castaway::testing::{Fleet, Listener};
    use crate::signal::castaway::worker::testing::night;
    use crate::signal::castaway::Span;
    use crate::state::castaway::Answer;

    const HOUR: f64 = 3600.0;

    /// The state at `now_s`, with an answer worked out every ten minutes
    /// from `first`, heard through `spans`.
    fn heard(spans: &[Span], first: f64, now_s: f64) -> (CastawayState, Instant) {
        let fleet = Fleet::new(6);
        let l = Listener {
            fleet: &fleet,
            place: (47.497, 19.04),
            crystal: |_| 1.5,
            open: |_, up| if up > 5.0 { 0.8 } else { 0.0 },
            seed: 4,
        };
        let calls: Vec<Call> = l
            .calls(0.0, now_s)
            .into_iter()
            .filter(|c| spans.iter().any(|s| (s.from..=s.to).contains(&c.t)))
            .collect();
        let mut at = Vec::new();
        let mut t = first;
        while t < now_s {
            at.push(t);
            t += 600.0;
        }
        at.push(now_s);
        let c = night(&calls, spans, &at);
        let origin = c.origin.unwrap();
        (c, origin + Duration::from_secs_f64(now_s))
    }

    fn whole(to: f64) -> [Span; 1] {
        [Span { from: 0.0, to }]
    }

    /// One that is up, past its highest, foretold and well heard.
    fn followed(c: &CastawayState, now: Instant) -> Satellite {
        c.last_heard
            .keys()
            .map(|n| of(c, *n, now))
            .find(|s| {
                s.late.value().is_some()
                    && s.now.value().is_some()
                    && s.pass.value().is_some_and(|p| p.highest_in_s < -60.0)
            })
            .expect("one that is up and was foretold")
    }

    #[test]
    fn one_that_was_never_heard_says_so_everywhere() {
        let (c, now) = heard(&whole(HOUR), HOUR, HOUR);
        let s = of(&c, 120, now);
        let why = Some("this satellite has not been heard");
        assert_eq!(s.heard_ago_s.absent(), why);
        assert_eq!((s.now.absent(), s.pass.absent()), (why, why));
        assert_eq!((s.foretold.absent(), s.late.absent()), (why, why));
        assert_eq!((s.earlier.absent(), s.next.absent()), (why, why));
        assert_eq!(s.you.absent(), why);
        // The picture is everybody's.
        assert!(s.beams.value().is_some());
        let s = of(&CastawayState::default(), 3, Instant::now());
        assert!(s.beams.absent().is_some());
    }

    #[test]
    fn a_followed_one_is_told_whole() {
        let (c, now) = heard(&whole(3.0 * HOUR), HOUR, 3.0 * HOUR);
        let s = followed(&c, now);
        let (at, pass) = (s.now.value().unwrap(), s.pass.value().unwrap());
        assert!((700.0..860.0).contains(&at.height_km), "{at:?}");
        assert!(at.coming_km_s < 0.0, "past its highest it goes: {at:?}");
        assert!(at.range_km >= pass.nearest_km - 5.0);
        assert!(pass.rose_ago_s > 0.0 && pass.sets_in_s > 0.0);
        assert!(pass.not_listening.is_empty(), "{:?}", pass.not_listening);
        let late = s.late.value().unwrap();
        assert!(late.by_s.abs() < 4.0, "{late:?}");
        assert!(s.foretold.value().unwrap().made_before_s > 0.0);
        assert!(s.you.value().is_some() && s.last_beam.value().is_some());
        assert!(s.next.value().unwrap().in_s > pass.sets_in_s);
    }

    /// Each call gives a beam or a height, never both, and all that it says
    /// to everybody.
    #[test]
    fn a_call_says_a_beam_or_a_height() {
        let (c, now) = heard(&whole(3.0 * HOUR), HOUR, 3.0 * HOUR);
        let calls = followed(&c, now).pass.value().unwrap().calls.clone();
        assert!(calls.iter().any(|c| c.beam.is_some()));
        assert!(calls.iter().any(|c| c.height_km.is_some()));
        for c in calls {
            assert_ne!(c.beam.is_some(), c.height_km.is_some(), "{c:?}");
            assert_eq!(c.again_in_s, Some(4.32));
            assert_eq!(
                (c.broadcast_slot, c.broadcast_sub_band),
                (Some(1), Some(17))
            );
        }
    }

    #[test]
    fn a_pass_nobody_foretold_says_the_next_one_is() {
        let (c, now) = heard(&whole(HOUR), HOUR, HOUR);
        let s = c
            .last_heard
            .keys()
            .map(|n| of(&c, *n, now))
            .find(|s| s.now.value().is_some())
            .unwrap();
        let why = s.foretold.absent().unwrap();
        assert!(why.ends_with("the next one is foretold"), "{why}");
        assert_eq!(s.late.absent(), Some(why));
    }

    /// A retune in the middle of a pass is not silence of the satellite's.
    #[test]
    fn where_nobody_listened_is_said() {
        let to = 3.0 * HOUR;
        let hole = Span {
            from: to - 200.0,
            to: to - 100.0,
        };
        let spans = [
            Span {
                from: 0.0,
                to: hole.from,
            },
            Span { from: hole.to, to },
        ];
        let (c, now) = heard(&spans, HOUR, to);
        let s = c
            .last_heard
            .keys()
            .map(|n| of(&c, *n, now))
            .find(|s| {
                s.pass
                    .value()
                    .is_some_and(|p| p.rose_ago_s > 250.0 && p.sets_in_s > 0.0)
            })
            .unwrap();
        let gaps = &s.pass.value().unwrap().not_listening;
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        assert!((gaps[0].from_ago_s - 200.0).abs() < 0.1 && (gaps[0].to_ago_s - 100.0).abs() < 0.1);
    }

    /// The screen stays with one that has set, and tells its earlier passes
    /// apart from that.
    #[test]
    fn one_that_has_set_keeps_its_last_pass() {
        let (c, now) = heard(&whole(4.0 * HOUR), HOUR, 4.0 * HOUR);
        let set = c
            .last_heard
            .keys()
            .map(|n| of(&c, *n, now))
            .find(|s| {
                s.now.value().is_none()
                    && s.pass.value().is_some()
                    && s.earlier.value().is_some_and(|e| !e.is_empty())
            })
            .unwrap();
        assert_eq!(set.now.absent(), Some("under the horizon"));
        assert_eq!(set.you.absent(), Some("under the horizon"));
        let pass = set.pass.value().unwrap();
        assert!(pass.sets_in_s < 0.0 && !pass.calls.is_empty());
        let earlier = set.earlier.value().unwrap();
        assert!(earlier
            .iter()
            .all(|e| e.ago_s > pass.rose_ago_s + HOUR / 2.0));
        assert!(earlier.iter().all(|e| (0.0..=1.0).contains(&e.heard)));
    }

    /// What was said before it rose is what stands, however often the night
    /// is worked out again.
    #[test]
    fn a_forecast_does_not_change_once_the_satellite_is_up() {
        let (mut c, _) = heard(&whole(3.0 * HOUR), HOUR, 3.0 * HOUR);
        let t = 3.0 * HOUR;
        let begun = |c: &CastawayState| {
            let mut out: Vec<Arc<Forecast>> = Vec::new();
            for f in c.foretold.values().flatten() {
                if f.flight.rise <= t && f.flight.set > t {
                    out.push(Arc::clone(f));
                }
            }
            out
        };
        let before = begun(&c);
        assert!(!before.is_empty());
        let again = Answer::new(c.answer.as_ref().unwrap().solution.clone(), t + 60.0);
        c.answered(again);
        assert_eq!(begun(&c), before);
        assert!(c.foretold.values().all(|f| f.len() <= 2));
        c.forget();
        assert!(c.foretold.is_empty() && c.passes.is_empty() && c.spans.is_empty());
    }

    #[test]
    fn a_new_pass_lets_the_old_ones_calls_go() {
        let (c, _) = heard(&whole(4.0 * HOUR), 4.0 * HOUR, 4.0 * HOUR);
        for calls in c.passes.values() {
            assert!(!calls.is_empty());
            assert!(calls.windows(2).all(|c| c[1].t - c[0].t <= 300.0));
        }
    }
}
