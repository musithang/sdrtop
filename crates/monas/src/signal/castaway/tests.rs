// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

use super::testing::{recorded, Fleet, Listener};
use super::*;
use crate::geo::sphere::distance_km;
use monas_dsp::testkit::Rng;

const HOUR: f64 = 3600.0;
const HERE: (f64, f64) = (47.5, 19.0);

/// A window looking south-west with a low roof across the way.
fn window(bearing: f64, up: f64) -> f64 {
    let aside = ((bearing - 220.0 + 180.0).rem_euclid(360.0) - 180.0).abs();
    match () {
        _ if up < 6.0 => 0.0,
        _ if aside > 85.0 => 0.03,
        _ if (200.0..230.0).contains(&bearing) && up < 25.0 => 0.0,
        _ => 0.9,
    }
}

fn roof(_: f64, up: f64) -> f64 {
    if up < 6.0 {
        0.0
    } else {
        0.9
    }
}

fn listener(fleet: &Fleet) -> Listener<'_> {
    Listener {
        fleet,
        place: HERE,
        crystal: |_| 0.4,
        open: roof,
        seed: 7,
    }
}

fn all(to: f64) -> [Span; 1] {
    [Span { from: 0.0, to }]
}

fn found(s: &Solution) -> &Place {
    match &s.place {
        Where::Found(p) => p,
        other => panic!("{other:?}, {} passes, {} odd", s.passes, s.odd),
    }
}

#[test]
fn the_place_and_the_crystal_come_back_from_two_hours_on_a_roof() {
    let fleet = Fleet::new(1);
    let s = solve(&listener(&fleet).calls(0.0, 2.0 * HOUR), &all(2.0 * HOUR));
    let p = found(&s);
    assert!(distance_km(p.at, HERE) < 0.5, "{p:?}");
    assert!((50.0..75.0).contains(&p.residual_hz), "{p:?}");
    assert!(
        p.crystal.iter().all(|h| (h.ppm - 0.4).abs() < 0.01),
        "{p:?}"
    );
    assert!(p.chance_km.is_some_and(|c| c.0.max(c.1) < 0.5), "{p:?}");
    assert_eq!(s.odd, 0);
}

/// Whatever the calls agree on, the part they all share is in it.
#[test]
fn a_place_is_never_said_to_be_better_than_was_ever_shown() {
    let fleet = Fleet::new(1);
    let s = solve(&listener(&fleet).calls(0.0, 6.0 * HOUR), &all(6.0 * HOUR));
    assert!(found(&s).within_km >= LEAST_KM);
}

#[test]
fn a_crystal_that_warms_is_followed_by_the_hour() {
    let fleet = Fleet::new(2);
    let l = Listener {
        crystal: |t| -0.5 + t / HOUR * 0.1,
        open: window,
        ..listener(&fleet)
    };
    let s = solve(&l.calls(0.0, 5.0 * HOUR), &all(5.0 * HOUR));
    let p = found(&s);
    assert_eq!(p.crystal.len(), 5);
    for (i, h) in p.crystal.iter().enumerate() {
        assert!((h.ppm + 0.45 - 0.1 * i as f64).abs() < 0.03, "{h:?}");
    }
    assert!(distance_km(p.at, HERE) < 2.0, "{p:?}");
}

#[test]
fn before_three_passes_it_is_under_a_beam_and_no_more() {
    let fleet = Fleet::new(1);
    let calls = listener(&fleet).calls(0.0, 3.0 * HOUR);
    let one: Vec<Call> = calls
        .iter()
        .filter(|c| c.satellite == calls[0].satellite && c.t < 1200.0)
        .copied()
        .collect();
    let s = solve(&one, &all(1200.0));
    let Where::Under {
        satellite,
        at,
        within_km,
        ..
    } = s.place
    else {
        panic!("{:?}", s.place)
    };
    assert_eq!((satellite, within_km), (calls[0].satellite, 200.0));
    assert!(distance_km(at, HERE) < 700.0);
    assert_eq!(s.sky, None);
}

#[test]
fn nothing_heard_is_nothing_known() {
    let s = solve(&[], &all(HOUR));
    assert_eq!(s.place, Where::Unknown);
    assert!(s.orbits.is_empty() && s.sky.is_none() && s.passes == 0);
}

/// A call read wrong names another satellite, or another place, or both.
#[test]
fn two_wrong_calls_in_a_hundred_change_nothing() {
    let fleet = Fleet::new(3);
    let mut calls = listener(&fleet).calls(0.0, 3.0 * HOUR);
    let mut rng = Rng::new(4);
    let mut right = Vec::new();
    for c in calls.iter_mut() {
        if rng.next_u64() % 50 == 0 {
            c.satellite = (c.satellite + 7) % 128;
            c.km = [c.km[1], c.km[2], c.km[0]];
        } else {
            right.push(*c);
        }
    }
    let wrong = calls.len() - right.len();
    let without = solve(&right, &all(3.0 * HOUR));
    let with = solve(&calls, &all(3.0 * HOUR));
    let moved = distance_km(found(&with).at, found(&without).at);
    assert!(moved < 0.1, "{moved} km");
    let caught = with.odd + with.waiting - without.odd - without.waiting;
    assert!(caught >= wrong * 9 / 10, "{caught} of {wrong}");
}

#[test]
fn a_place_by_the_date_line_or_in_the_south_is_found_as_well() {
    for (i, place) in [(-17.7, 179.9), (-33.9, -70.6), (64.1, -179.95), (0.1, 0.05)]
        .into_iter()
        .enumerate()
    {
        let fleet = Fleet::new(10 + i as u64);
        let l = Listener {
            place,
            ..listener(&fleet)
        };
        let s = solve(&l.calls(0.0, 3.0 * HOUR), &all(3.0 * HOUR));
        assert!(
            distance_km(found(&s).at, place) < 1.0,
            "{place:?} {:?}",
            s.place
        );
    }
}

#[test]
fn two_evenings_with_a_day_between_are_one_answer() {
    let fleet = Fleet::new(5);
    let l = listener(&fleet);
    let late = 26.0 * HOUR;
    let mut calls = l.calls(0.0, 1.5 * HOUR);
    calls.extend(l.calls(late, late + 1.5 * HOUR));
    let spans = [
        Span {
            from: 0.0,
            to: 1.5 * HOUR,
        },
        Span {
            from: late,
            to: late + 1.5 * HOUR,
        },
    ];
    let s = solve(&calls, &spans);
    let p = found(&s);
    assert!(distance_km(p.at, HERE) < 1.0, "{p:?}");
    assert!(p.crystal.len() <= 5, "{:?}", p.crystal);
}

#[test]
fn the_window_and_the_roof_across_the_way_come_back() {
    let fleet = Fleet::new(6);
    let l = Listener {
        open: window,
        ..listener(&fleet)
    };
    let s = solve(&l.calls(0.0, 24.0 * HOUR), &all(24.0 * HOUR));
    let sky = s.sky.as_ref().unwrap();
    let Facing::Towards {
        bearing_deg,
        within_deg,
    } = sky.facing()
    else {
        panic!("{:?}", sky.facing())
    };
    assert!((bearing_deg - 220.0).abs() < 6.0, "{bearing_deg}");
    assert!((10.0..20.0).contains(&within_deg), "{within_deg}");
    let cell = |bearing: f64, up: f64| sky.cells[(up / 3.0) as usize][(bearing / 5.0) as usize];
    // The roof, over it, the open side, and behind the house.
    assert!(cell(215.0, 16.0).share().unwrap() < 0.1);
    assert!(cell(215.0, 34.0).share().unwrap() > 0.6);
    assert!(cell(270.0, 16.0).share().unwrap() > 0.6);
    assert!(cell(40.0, 16.0).share().unwrap() < 0.3);
    assert!(cell(215.0, 16.0).passes >= 3);
}

#[test]
fn an_open_roof_faces_nowhere() {
    let fleet = Fleet::new(6);
    let calls = listener(&fleet).calls(0.0, 24.0 * HOUR);
    let day = solve(&calls, &all(24.0 * HOUR)).sky.unwrap();
    assert_eq!(day.facing(), Facing::AllRound);
}

#[test]
fn the_window_is_known_once_every_bearing_was_flown_through() {
    let fleet = Fleet::new(6);
    let l = Listener {
        open: window,
        ..listener(&fleet)
    };
    let calls = l.calls(0.0, 3.0 * HOUR);
    let sky = solve(&calls, &all(3.0 * HOUR)).sky.unwrap();
    let Facing::Towards {
        bearing_deg,
        within_deg,
    } = sky.facing()
    else {
        panic!("{:?}", sky.facing())
    };
    assert!((bearing_deg - 220.0).abs() < 20.0, "{bearing_deg}");
    assert_eq!(within_deg, 20.0);
}

/// Everything heard, but half the horizon not flown past yet: no direction.
#[test]
fn one_side_nobody_flew_past_is_not_called_shut() {
    let fleet = Fleet::new(6);
    let calls = listener(&fleet).calls(0.0, 0.3 * HOUR);
    let sky = solve(&calls, &all(0.3 * HOUR)).sky.unwrap();
    assert!(
        matches!(sky.facing(), Facing::Early(n) if (1..36).contains(&n)),
        "{:?}",
        sky.facing()
    );
    assert!(sky.round().iter().any(|s| s.is_none()));
    // Where nobody has flown there is no share, not a share of none.
    assert!(sky
        .cells
        .iter()
        .flatten()
        .any(|c| c.there == 0 && c.share().is_none()));
}

#[test]
fn an_edge_needs_three_separate_passes() {
    let fleet = Fleet::new(6);
    let calls = listener(&fleet).calls(0.0, 12.0 * HOUR);
    let day = solve(&calls, &all(12.0 * HOUR)).sky.unwrap();
    assert!(day.ways().iter().all(|w| w.half_from_deg.is_some()));
    let mut few = day.clone();
    few.trails.truncate(2);
    assert!(few.ways().iter().any(|w| w.share.is_some()));
    assert!(few.ways().iter().all(|w| w.half_from_deg.is_none()));
    // The same pass in two pieces is still one.
    few.trails = vec![day.trails[0].clone(); 4];
    assert!(few.ways().iter().all(|w| w.half_from_deg.is_none()));
}

#[test]
fn a_trail_breaks_where_the_radio_was_not_listening() {
    let fleet = Fleet::new(8);
    let calls = listener(&fleet).calls(0.0, 2.0 * HOUR);
    let whole = solve(&calls, &all(2.0 * HOUR)).sky.unwrap();
    // Two minutes out of the middle of the longest pass.
    let long = whole.trails.iter().max_by_key(|t| t.points.len()).unwrap();
    let mid = long.points[long.points.len() / 2].t;
    let spans = [
        Span {
            from: 0.0,
            to: mid - 60.0,
        },
        Span {
            from: mid + 60.0,
            to: 2.0 * HOUR,
        },
    ];
    let broken = solve(&calls, &spans).sky.unwrap();
    let parts: Vec<_> = broken
        .trails
        .iter()
        .filter(|t| (t.satellite, t.pass) == (long.satellite, long.pass))
        .collect();
    assert_eq!(parts.len(), 2);
    for trail in &broken.trails {
        let gap = trail.points.windows(2).all(|p| p[1].t - p[0].t == 10.0);
        assert!(gap, "SV {}", trail.satellite);
    }
}

/// The radio was off, or lost samples: the satellites that went over then
/// were not kept out by anything.
#[test]
fn time_not_listened_to_blocks_nothing() {
    let fleet = Fleet::new(8);
    let mut calls = listener(&fleet).calls(0.0, 12.0 * HOUR);
    calls.retain(|c| c.t < 4.0 * HOUR || c.t > 8.0 * HOUR);
    let spans = [
        Span {
            from: 0.0,
            to: 4.0 * HOUR,
        },
        Span {
            from: 8.0 * HOUR,
            to: 12.0 * HOUR,
        },
    ];
    let heard = |spans: &[Span]| {
        let sky = solve(&calls, spans).sky.unwrap();
        let sum =
            |f: fn(&sky::Cell) -> u32| sky.cells[4..].iter().flatten().map(f).sum::<u32>() as f64;
        sum(|c| c.heard) / sum(|c| c.there)
    };
    let (told, untold) = (heard(&spans), heard(&all(12.0 * HOUR)));
    assert!(told > 0.95 && untold < 0.8, "{told} {untold}");
}

/// Real calls, at a window in Doha in 2020 whose place its publishers give
/// (Oligeri, Sciancalepore, Di Pietro; CC BY 4.0). Not in the repository: one
/// line a call, of the start's Unix time, milliseconds since, satellite, beam,
/// latitude, longitude, height in km, confidence and hertz.
#[test]
#[ignore = "needs a recording: MONAS_CASTAWAY_CALLS"]
fn a_day_at_doha_comes_out_where_the_window_was() {
    let path = std::env::var("MONAS_CASTAWAY_CALLS").expect("a path");
    let span = std::env::var("MONAS_CASTAWAY_HOURS").unwrap_or("0,24".into());
    let (from, to) = span.split_once(',').expect("from,to");
    let (from, to): (f64, f64) = (from.parse().unwrap(), to.parse().unwrap());
    let (calls, spans) = recorded(&path, from, to);
    let begun = std::time::Instant::now();
    let s = solve(&calls, &spans);
    let took = begun.elapsed();
    let p = found(&s);
    println!(
        "{} calls, {} odd, {} passes, {} orbits, {took:.1?}\nplace {:.5} {:.5} within {:.1} km, chance {:.2?}, residual {:.1} Hz, {} left out\ncrystal {:.3} to {:.3} ppm\nfacing {:.1?}, {} bearings, pieces {:.0?}",
        calls.len(), s.odd, s.passes, s.orbits.len(),
        p.at.0, p.at.1, p.within_km, p.chance_km, p.residual_hz, p.left_out,
        p.crystal.iter().map(|h| h.ppm).fold(f64::MAX, f64::min),
        p.crystal.iter().map(|h| h.ppm).fold(f64::MIN, f64::max),
        s.sky.as_ref().unwrap().facing(), s.sky.as_ref().unwrap().round().iter().flatten().count(),
        s.sky.as_ref().unwrap().pieces(),
    );
    println!("another satellite's by its beat: {:?}", s.misread);
    if let Ok(want) = std::env::var("MONAS_CASTAWAY_WANT") {
        let v: Vec<f64> = want.split(',').map(|v| v.parse().unwrap()).collect();
        println!(
            "from the place given: {:.3} km",
            distance_km(p.at, (v[0], v[1]))
        );
        assert!(distance_km(p.at, (v[0], v[1])) < 0.5);
        assert!(matches!(s.sky.unwrap().facing(),
            Facing::Towards { bearing_deg, .. } if (bearing_deg - v[2]).abs() < 10.0));
    }
}

/// What one sky knows and the other does not is no difference.
#[test]
fn a_cell_only_one_sky_knows_is_not_compared() {
    use super::sky::{compare, Cell, UP, WAYS};
    let cell = |heard, passes| Cell {
        there: 10,
        heard,
        passes,
    };
    let mut now = vec![[cell(5, 3); WAYS]; UP];
    let mut then = now.clone();
    assert_eq!(compare(&now, &then), [Some((0.5, 0.5)); WAYS]);
    // Two passes there, shut: left out. Three passes: in.
    now[8][2] = cell(0, 2);
    assert_eq!(compare(&now, &then)[2], Some((0.5, 0.5)));
    now[8][2] = cell(0, 3);
    let (a, b) = compare(&now, &then)[2].unwrap();
    assert!(a < 0.48 && b == 0.5, "{a} {b}");
    // Too few rows in common, no answer.
    for row in then.iter_mut().skip(5) {
        row[4] = cell(9, 1);
    }
    assert_eq!(compare(&now, &then)[4], None);
}

/// How far two skies of one window that did not move differ, by hand from a
/// recording: `MONAS_CASTAWAY_CALLS`, in pieces of `MONAS_CASTAWAY_PIECE`
/// hours (12) from hour 24 to 96.
#[test]
#[ignore = "needs a recording"]
fn what_a_still_window_differs_by() {
    let path = std::env::var("MONAS_CASTAWAY_CALLS").expect("a file of calls");
    let long = std::env::var("MONAS_CASTAWAY_PIECE").map_or(12.0, |v| v.parse().unwrap());
    let mut skies = Vec::new();
    let mut from = 24.0;
    while from + long <= 96.0 {
        let (calls, spans) = super::testing::recorded(&path, from, from + long);
        if let Some(sky) = super::solve(&calls, &spans).sky {
            skies.push(sky.strips());
        }
        from += long;
    }
    let mut off = Vec::new();
    for (i, a) in skies.iter().enumerate() {
        for b in &skies[i + 1..] {
            off.extend(
                super::sky::compare(a, b)
                    .into_iter()
                    .flatten()
                    .map(|(x, y)| (x - y).abs() * 100.0),
            );
        }
    }
    off.sort_unstable_by(f64::total_cmp);
    let at = |p: f64| off[((off.len() - 1) as f64 * p) as usize];
    println!(
        "{} skies of {long} h, {} ways compared: median {:.1}, 95 % under {:.1}, worst {:.1} points",
        skies.len(),
        off.len(),
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

/// By hand, on a recording: how late each pass came after what was said of it
/// from the hours before, and where the beams lie after two hours against
/// where they lie after a day. `MONAS_CASTAWAY_HOURS=from,to`.
#[test]
#[ignore = "needs a recording: MONAS_CASTAWAY_CALLS"]
fn how_late_the_passes_come() {
    let path = std::env::var("MONAS_CASTAWAY_CALLS").unwrap();
    let hours = std::env::var("MONAS_CASTAWAY_HOURS").unwrap_or("0,24".into());
    let (from, to) = hours.split_once(',').unwrap();
    let (from, to): (f64, f64) = (from.parse().unwrap(), to.parse().unwrap());
    let (calls, spans) = recorded(&path, from, to);
    // By how long before the pass it was said.
    let mut late: Vec<(f64, forecast::Late)> = Vec::new();
    let mut heard = 0;
    let mut early = None;
    for told in 1..(to - from) as usize {
        let t = told as f64 * HOUR;
        let known: Vec<Span> = spans
            .iter()
            .filter(|s| s.from < t)
            .map(|s| Span {
                to: s.to.min(t),
                ..*s
            })
            .collect();
        let s = solve(&calls[..calls.partition_point(|c| c.t < t)], &known);
        if told == 2 {
            early = Some(s.beams.clone());
        }
        for f in s.foretell(t) {
            let of: Vec<Call> = calls
                .iter()
                .filter(|c| c.satellite == f.satellite && c.t > f.flight.rise)
                .take_while(|c| c.t < f.flight.set)
                .copied()
                .collect();
            heard += usize::from(of.len() >= 40);
            if let Some(l) = forecast::late(&f, &of).filter(|_| of.len() >= 40) {
                late.push(((f.flight.rise - t) / HOUR, l));
            }
        }
    }
    println!("{} forecasts of {heard} passes with 40 calls", late.len());
    for (a, b) in [(0.0, 1.0), (1.0, 3.0), (3.0, 14.0)] {
        let some = || late.iter().filter(|l| (a..b).contains(&l.0)).map(|l| l.1);
        let part = |of: fn(&forecast::Late) -> f64, q: f64| {
            let mut v: Vec<f64> = some().map(|l| of(&l).abs()).collect();
            v.sort_by(f64::total_cmp);
            v.get((v.len() as f64 * q) as usize)
                .copied()
                .unwrap_or(f64::NAN)
        };
        println!(
            "{a:2.0} to {b:2.0} h before, {}: late by {:.2} s half of the time, {:.2} in 90 %, {:.2} at most; within {:.2}; crystal {:.0} Hz, {:.0}",
            some().count(),
            part(|l| l.by_s, 0.5),
            part(|l| l.by_s, 0.9),
            part(|l| l.by_s, 0.999),
            part(|l| l.within_s, 0.5),
            part(|l| l.off_hz, 0.5),
            part(|l| l.off_hz, 0.9),
        );
    }
    let whole = solve(&calls, &spans).beams;
    if let Some(early) = early {
        let mut off: Vec<f64> = std::iter::zip(early.0, whole.0)
            .filter_map(|(a, b)| {
                let (a, b) = (a?, b?);
                Some((a.ahead_km - b.ahead_km).hypot(a.right_km - b.right_km))
            })
            .collect();
        off.sort_by(f64::total_cmp);
        println!("after two hours {} beams, off by {:.0?} km", off.len(), off);
    }
}

/// By hand: what the beams and the forecasts add to working out two days.
#[test]
#[ignore = "needs a recording: MONAS_CASTAWAY_CALLS"]
fn what_following_costs() {
    let path = std::env::var("MONAS_CASTAWAY_CALLS").unwrap();
    let (calls, spans) = recorded(&path, 0.0, 48.0);
    let t = std::time::Instant::now();
    let s = solve(&calls, &spans);
    let solved = t.elapsed();
    let t = std::time::Instant::now();
    let beams = Beams::learn(&calls, &s.orbits);
    let learnt = t.elapsed();
    let t = std::time::Instant::now();
    let told = s.foretell(48.0 * HOUR);
    println!(
        "{} calls: solved in {solved:?}, of it the beams {learnt:?} ({}); {} forecasts {:?}",
        calls.len(),
        beams.0.iter().flatten().count(),
        told.len(),
        t.elapsed()
    );
}
