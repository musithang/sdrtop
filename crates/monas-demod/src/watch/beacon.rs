// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What was heard of one beacon's ten seconds: how many of its four
//! one-second dashes, and when its keying began.
//!
//! The beacons of the International Beacon Project send their call sign at
//! 22 words a minute, then four dashes of one second at 100, 10, 1 and 0.1
//! watts. The call's length differs from beacon to beacon, so the dashes
//! have no fixed second in the turn; they are told from the call by their
//! length instead (a Morse dash at 22 words a minute is about 0.16 s). Each
//! is ten times weaker than the one before, so what is heard of them is
//! always the first few: three heard means 1 watt reached the listener and
//! 0.1 watt did not.

/// How far over the floor a dash or the keying must stand, dB.
pub const BEACON_HEARD_DB: f64 = 6.0;

/// How long a run may be, seconds, to count as one dash: a second, give or
/// take the level's own sampling.
const DASH_S: f64 = 1.0;
const DASH_SLACK_S: f64 = 0.3;

/// The runs at or over [`BEACON_HEARD_DB`]: their start and their length,
/// seconds.
fn runs(levels_db: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let step = sampling_s(levels_db);
    let mut out = Vec::new();
    let mut open: Option<(f64, f64)> = None;
    for &(t, db) in levels_db {
        let on = db >= BEACON_HEARD_DB;
        match (&mut open, on) {
            (Some((_, last)), true) => *last = t,
            (None, true) => open = Some((t, t)),
            (Some((first, last)), false) => {
                out.push((*first, *last - *first + step));
                open = None;
            }
            (None, false) => {}
        }
    }
    if let Some((first, last)) = open {
        out.push((first, last - first + step));
    }
    out
}

/// The level's spacing, seconds: the median gap between its samples.
fn sampling_s(levels_db: &[(f64, f64)]) -> f64 {
    let mut gaps: Vec<f64> = levels_db.windows(2).map(|w| w[1].0 - w[0].0).collect();
    if gaps.is_empty() {
        return 0.0;
    }
    gaps.sort_by(f64::total_cmp);
    gaps[gaps.len() / 2]
}

/// Which of the four dashes were heard, from the levels over one turn
/// (seconds into it, dB over the floor). Two dashes the sampling ran
/// together count as two.
pub fn dashes(levels_db: &[(f64, f64)]) -> [bool; 4] {
    let mut n = 0usize;
    for (_, len) in runs(levels_db) {
        n += dash_count(len).unwrap_or(0);
    }
    let mut out = [false; 4];
    for heard in out.iter_mut().take(n.min(4)) {
        *heard = true;
    }
    out
}

/// How many dashes a run of `len` seconds is; None for a run no whole
/// number of dashes long.
fn dash_count(len: f64) -> Option<usize> {
    let k = (len / DASH_S).round();
    (k >= 1.0 && (len - k * DASH_S).abs() <= DASH_SLACK_S * k).then_some(k as usize)
}

/// The quiet a call begins after, seconds: longer than the gap between
/// two words of Morse at the beacons' 22 words a minute.
const QUIET_BEFORE_S: f64 = 0.5;

/// When the call's keying began, seconds into the turn; None if it was not
/// heard beginning. A call begins after quiet: the turn's first run, unless
/// it was already on at the turn's first level (it began in the turn
/// before, the host's clock early), or a run after [`QUIET_BEFORE_S`] with
/// nothing keyed. A run one or two dashes long is a dash of the turn before
/// run over into this one (the host's clock late), never the call.
pub fn keying_start(levels_db: &[(f64, f64)]) -> Option<f64> {
    let first = levels_db.first()?.0;
    let mut quiet_since = None::<f64>;
    for (t, len) in runs(levels_db) {
        let after_quiet = match quiet_since {
            None => t > first,
            Some(end) => t - end >= QUIET_BEFORE_S,
        };
        if after_quiet && !matches!(dash_count(len), Some(1 | 2)) {
            return Some(t);
        }
        quiet_since = Some(t + len);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn sampled every 0.1 s: the call's Morse from `from` s at the
    /// first dash's level, then four dashes with 0.3 s between them at the
    /// given levels; the floor, 0 dB, everywhere else.
    fn turn(from: f64, dash_db: [f64; 4]) -> Vec<(f64, f64)> {
        // A call of dots and dashes at 22 words a minute (a unit 55 ms),
        // about 3.5 s long.
        let mut keyed: Vec<(f64, f64, f64)> = Vec::new();
        let mut t = from;
        for (i, units) in [1u32, 3, 1, 1, 3, 3, 1, 3, 1, 1, 1, 3]
            .iter()
            .cycle()
            .take(24)
            .enumerate()
        {
            let len = f64::from(*units) * 0.055;
            keyed.push((t, t + len, dash_db[0]));
            t += len + if i % 4 == 3 { 0.165 } else { 0.055 };
        }
        t += 0.4;
        for db in dash_db {
            keyed.push((t, t + 1.0, db));
            t += 1.3;
        }
        (0..100)
            .map(|i| {
                let at = f64::from(i) * 0.1;
                let db = keyed
                    .iter()
                    .filter(|(a, b, _)| at >= *a - 0.02 && at < *b)
                    .map(|k| k.2)
                    .fold(0.0, f64::max);
                (at, db)
            })
            .collect()
    }

    #[test]
    fn a_full_power_beacon_fills_four_dashes() {
        assert_eq!(dashes(&turn(0.0, [40.0, 30.0, 20.0, 10.0])), [true; 4]);
    }

    #[test]
    fn a_weak_one_only_the_first() {
        assert_eq!(
            dashes(&turn(0.0, [15.0, 5.0, -5.0, -15.0])),
            [true, false, false, false]
        );
    }

    #[test]
    fn three_steps_mean_one_watt_came_through() {
        assert_eq!(
            dashes(&turn(0.0, [32.0, 22.0, 12.0, 2.0])),
            [true, true, true, false]
        );
    }

    #[test]
    fn nothing_heard_is_no_dash() {
        assert_eq!(dashes(&turn(0.0, [3.0, -7.0, -17.0, -27.0])), [false; 4]);
        assert_eq!(keying_start(&turn(0.0, [3.0, -7.0, -17.0, -27.0])), None);
    }

    #[test]
    fn the_keying_starts_at_the_slot() {
        let on_time = keying_start(&turn(0.05, [30.0, 20.0, 10.0, 0.0])).unwrap();
        assert!((on_time - 0.05).abs() <= 0.1, "{on_time}");
        let late = keying_start(&turn(2.4, [30.0, 20.0, 10.0, 0.0])).unwrap();
        assert!((late - 2.4).abs() <= 0.1, "{late}");
    }

    /// The host's clock 2.4 s late: the last turn's fourth dash runs into
    /// this one, and is not taken for the keying.
    #[test]
    fn a_dash_run_over_from_the_last_turn_is_not_the_keying() {
        let levels: Vec<(f64, f64)> = turn(2.4, [30.0, 20.0, 10.0, 0.0])
            .into_iter()
            .map(|(t, db)| (t, if (0.1..1.1).contains(&t) { 25.0 } else { db }))
            .collect();
        let k = keying_start(&levels).unwrap();
        assert!((k - 2.4).abs() <= 0.1, "{k}");
    }

    /// The host's clock 2 s early: the call began in the last turn, and this
    /// one shows only its end and the dashes, so it says nothing of when.
    #[test]
    fn a_call_begun_in_the_last_turn_is_not_this_ones() {
        let levels: Vec<(f64, f64)> = turn(0.0, [30.0, 20.0, 10.0, 0.0])
            .into_iter()
            .map(|(t, db)| (t - 2.0, db))
            .filter(|(t, _)| *t >= 0.0)
            .collect();
        assert_eq!(keying_start(&levels), None);
    }

    #[test]
    fn the_call_is_not_counted_as_dashes() {
        let only_call: Vec<(f64, f64)> = turn(0.0, [30.0, 20.0, 10.0, 0.0])
            .into_iter()
            .map(|(t, db)| (t, if t < 3.5 { db } else { 0.0 }))
            .collect();
        assert_eq!(dashes(&only_call), [false; 4]);
    }
}
