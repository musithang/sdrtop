// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Whose call it was, by when it came and at what pitch.
//!
//! A satellite has one place for ring calls in every 90 ms, whichever beam it
//! calls down. So all its calls come in on one grid, which shifts by
//! microseconds as it nears, and their pitch lies on one smooth curve. A burst
//! that was found and could not be read, yet falls on both, is taken for that
//! satellite's: one of anything else meets the grid to within a millisecond
//! once in forty-five times, and the curve besides once in some hundreds.
//!
//! That says nothing of what the burst said, but its pitch is as good as a
//! read call's. It also shows a call up that was read wrong: one that stands
//! alone under its own number and falls on another's beat and curve.

use std::collections::BTreeMap;

use super::fit::robust;
use super::orbit::PASS_S;
use super::Call;

/// One ring slot to the next.
const BEAT_S: f64 = 0.09;
/// How near to the grid and the curve a burst must fall.
const BEAT_NEAR_S: f64 = 0.001;
const NEAR_HZ: f64 = 150.0;
/// The calls a curve is laid through: this far to both sides, at least so
/// many, and one of them no further than [`LAST_S`].
const ROUND_S: f64 = 60.0;
const CALLS: usize = 4;
const LAST_S: f64 = 30.0;
/// What a call is off by as a rule.
const SCALE_S: f64 = 1e-4;
const SCALE_HZ: f64 = 30.0;

/// A burst of a satellite that could not be read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Word {
    /// On the calls' clock.
    pub t: f64,
    /// Hertz over the ring channel, as the radio read it.
    pub offset_hz: f64,
    pub level_db: f32,
}

/// Calls and words, each with whoever sent it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sorted {
    /// Without those read wrong.
    pub calls: Vec<Call>,
    /// The satellite a misread call named, and when.
    pub misread: Vec<(u8, f64)>,
    /// By satellite, by time.
    pub words: BTreeMap<u8, Vec<Word>>,
}

/// Whether a burst falls on the beat and the curve of `calls`, one
/// satellite's by time.
fn fits(calls: &[Call], t: f64, offset_hz: f64) -> bool {
    let from = calls.partition_point(|c| c.t < t - ROUND_S);
    let to = calls.partition_point(|c| c.t <= t + ROUND_S);
    let near = &calls[from..to];
    let Some(nearest) = near
        .iter()
        .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
    else {
        return false;
    };
    if near.len() < CALLS || (nearest.t - t).abs() > LAST_S {
        return false;
    }
    let beat = |at: f64| (at - nearest.t + BEAT_S / 2.0).rem_euclid(BEAT_S) - BEAT_S / 2.0;
    // In tens of seconds from `t`, so what is wanted is the first unknown.
    let x = |c: &Call| (c.t - t) / 10.0;
    let grid = robust([0.0, 0.0], [1e-4, 1e-4], |q, out| {
        out.clear();
        out.extend(
            near.iter()
                .map(|c| (q[0] + q[1] * x(c) - beat(c.t)) / SCALE_S),
        );
    });
    if !grid.is_some_and(|q| (q[0] - beat(t)).abs() < BEAT_NEAR_S) {
        return false;
    }
    robust([nearest.offset_hz, 0.0, 0.0], [10.0; 3], |q, out| {
        out.clear();
        out.extend(
            near.iter()
                .map(|c| (q[0] + x(c) * (q[1] + x(c) * q[2]) - c.offset_hz) / SCALE_HZ),
        );
    })
    .is_some_and(|q| (q[0] - offset_hz).abs() < NEAR_HZ)
}

/// `calls` by time; `words` in any order.
pub fn sort(calls: &[Call], words: &[Word]) -> Sorted {
    let mut by_satellite: BTreeMap<u8, Vec<Call>> = BTreeMap::new();
    for c in calls {
        by_satellite.entry(c.satellite).or_default().push(*c);
    }
    // Of one satellite and no other.
    let whose = |t: f64, hz: f64| {
        let mut all = by_satellite.iter().filter(|(_, calls)| fits(calls, t, hz));
        let first = all.next().map(|(n, _)| *n);
        first.filter(|_| all.next().is_none())
    };
    let alone = |c: &Call| {
        let own = &by_satellite[&c.satellite];
        let from = own.partition_point(|o| o.t < c.t - PASS_S);
        own[from..]
            .iter()
            .take_while(|o| o.t <= c.t + PASS_S)
            .count()
            == 1
    };
    let mut out = Sorted::default();
    let mut words = words.to_vec();
    for c in calls {
        if alone(c) && whose(c.t, c.offset_hz).is_some() {
            out.misread.push((c.satellite, c.t));
            words.push(Word {
                t: c.t,
                offset_hz: c.offset_hz,
                level_db: c.level_db.unwrap_or(0.0),
            });
        } else {
            out.calls.push(*c);
        }
    }
    words.sort_by(|a, b| a.t.total_cmp(&b.t));
    for w in words {
        if let Some(n) = whose(w.t, w.offset_hz) {
            out.words.entry(n).or_default().push(w);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::testing::{Fleet, Listener};
    use super::super::{solve, solve_with, Span, Where};
    use super::*;
    use crate::geo::ellipsoid::Watcher;

    const PLACE: (f64, f64) = (47.497, 19.04);

    /// The calls of a made-up fleet put on its beat, with the way they come.
    fn on_the_beat(fleet: &Fleet, to: f64, open: fn(f64, f64) -> f64) -> Vec<Call> {
        seeded(fleet, to, open, 11)
    }

    fn seeded(fleet: &Fleet, to: f64, open: fn(f64, f64) -> f64, seed: u64) -> Vec<Call> {
        let l = Listener {
            fleet,
            place: PLACE,
            crystal: |_| 1.5,
            open,
            seed,
        };
        let watcher = Watcher::new(PLACE);
        let mut calls = l.calls(0.0, to);
        for c in &mut calls {
            let sent = (c.t / BEAT_S).round() * BEAT_S;
            let at = fleet.at(usize::from(c.satellite) - 2, sent);
            c.t = sent + watcher.look(at).range_km / 299_792.458;
        }
        calls.sort_by(|a, b| a.t.total_cmp(&b.t));
        calls
    }

    fn word(c: &Call) -> Word {
        Word {
            t: c.t,
            offset_hz: c.offset_hz,
            level_db: 0.0,
        }
    }

    /// Two of three calls were not read.
    fn weak(calls: &[Call]) -> (Vec<Call>, Vec<Call>) {
        let (read, not): (Vec<_>, Vec<_>) = calls.iter().enumerate().partition(|(i, _)| i % 3 == 0);
        let of = |v: Vec<(usize, &Call)>| v.into_iter().map(|(_, c)| *c).collect();
        (of(read), of(not))
    }

    #[test]
    fn an_unread_burst_goes_to_the_satellite_that_sent_it() {
        let fleet = Fleet::new(6);
        let calls = on_the_beat(&fleet, 3600.0, |_, up| f64::from(up > 10.0));
        let (read, not) = weak(&calls);
        let words: Vec<Word> = not.iter().map(word).collect();
        let s = sort(&read, &words);
        assert_eq!((s.calls.len(), s.misread.len()), (read.len(), 0));
        let (mut right, mut wrong) = (0, 0);
        for (n, words) in &s.words {
            for w in words {
                let sent = not.iter().find(|c| c.t == w.t).unwrap();
                if sent.satellite == *n {
                    right += 1;
                } else {
                    wrong += 1;
                }
            }
        }
        assert!(right * 10 >= not.len() * 8, "{right} of {}", not.len());
        assert!(wrong * 200 <= right, "{wrong} wrong, {right} right");
    }

    #[test]
    fn noise_is_nobodys() {
        let fleet = Fleet::new(6);
        let calls = on_the_beat(&fleet, 3600.0, |_, up| f64::from(up > 10.0));
        let mut rng = monas_dsp::testkit::Rng::new(4);
        let words: Vec<Word> = (0..5000)
            .map(|_| Word {
                t: 3600.0 * rng.unit(),
                offset_hz: 80_000.0 * (rng.unit() - 0.5),
                level_db: -2.0,
            })
            .collect();
        let s = sort(&calls, &words);
        let taken: usize = s.words.values().map(Vec::len).sum();
        assert!(taken <= 5, "{taken}");
    }

    /// What a weak call's own message can look like: a word a little later, a
    /// quarter of the symbol rate higher.
    #[test]
    fn a_second_word_inside_a_burst_is_nobodys() {
        let fleet = Fleet::new(6);
        let calls = on_the_beat(&fleet, 1200.0, |_, up| f64::from(up > 20.0));
        let words: Vec<Word> = calls
            .iter()
            .map(|c| Word {
                t: c.t + 0.0096,
                offset_hz: c.offset_hz + 6_250.0,
                level_db: -1.5,
            })
            .collect();
        let s = sort(&calls, &words);
        let taken: usize = s.words.values().map(Vec::len).sum();
        assert!(taken * 100 <= words.len(), "{taken} of {}", words.len());
    }

    #[test]
    fn a_call_read_under_a_wrong_number_is_found_out() {
        let fleet = Fleet::new(6);
        let mut calls = on_the_beat(&fleet, 1200.0, |_, up| f64::from(up > 20.0));
        let n = calls.len() / 2;
        let (right, t) = (calls[n].satellite, calls[n].t);
        calls[n].satellite = 120;
        let s = sort(&calls, &[]);
        assert_eq!(s.misread, [(120, t)]);
        assert_eq!(s.calls.len(), calls.len() - 1);
        assert_eq!(s.words[&right].len(), 1);
    }

    #[test]
    fn a_satellite_heard_once_is_let_stand() {
        let fleet = Fleet::new(6);
        let mut calls = on_the_beat(&fleet, 1200.0, |_, up| f64::from(up > 20.0));
        let n = calls.len() / 2;
        calls[n].satellite = 120;
        // Off the other's curve: whoever it is, it may be right.
        calls[n].offset_hz += 2_000.0;
        assert_eq!(sort(&calls, &[]).misread, []);
    }

    /// With few calls read, those only found add readings of the place and
    /// more of the sky.
    #[test]
    fn unread_bursts_count_for_the_place_and_the_sky() {
        let fleet = Fleet::new(6);
        let to = 2.0 * 3600.0;
        let calls = on_the_beat(&fleet, to, half_a_sky);
        let (read, not) = weak(&calls);
        let words: Vec<Word> = not.iter().map(word).collect();
        let spans = [Span { from: 0.0, to }];
        let (without, with) = (solve(&read, &spans), solve_with(&read, &words, &spans));
        let place = |s: &super::super::Solution| match &s.place {
            Where::Found(p) => p.clone(),
            _ => panic!("a place"),
        };
        let (a, b) = (place(&without), place(&with));
        assert!(b.calls > 2 * a.calls, "{} {}", a.calls, b.calls);
        assert!(off_km(&with) < b.within_km, "{} km", off_km(&with));
        let heard = |s: &super::super::Solution| -> u32 {
            let sky = s.sky.as_ref().unwrap();
            sky.cells.iter().flatten().map(|c| c.heard).sum()
        };
        assert!(heard(&with) > heard(&without));
        assert!(with.words.values().map(Vec::len).sum::<usize>() > read.len());
    }

    /// How far off the place is with and without them, over sixteen made-up
    /// listenings.
    #[test]
    #[ignore = "a minute of arithmetic"]
    fn unread_bursts_bring_the_place_nearer() {
        let fleet = Fleet::new(6);
        let to = 2.0 * 3600.0;
        let spans = [Span { from: 0.0, to }];
        let (mut without, mut with) = (0.0, 0.0);
        for seed in 0..16 {
            let calls = seeded(&fleet, to, half_a_sky, seed);
            let (read, not) = weak(&calls);
            let words: Vec<Word> = not.iter().map(word).collect();
            without += off_km(&solve(&read, &spans)).powi(2) / 16.0;
            with += off_km(&solve_with(&read, &words, &spans)).powi(2) / 16.0;
        }
        let (without, with) = (f64::sqrt(without), f64::sqrt(with));
        println!("{without:.2} km without, {with:.2} km with");
        assert!(with < 0.75 * without);
    }

    fn half_a_sky(bearing: f64, up: f64) -> f64 {
        f64::from(up > 15.0 && (120.0..320.0).contains(&bearing))
    }

    fn off_km(s: &super::super::Solution) -> f64 {
        match &s.place {
            Where::Found(p) => crate::geo::sphere::distance_km(p.at, PLACE),
            _ => panic!("a place"),
        }
    }
}
