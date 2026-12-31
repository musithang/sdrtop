// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Made-up nights for the panels' tests and their renders: a made-up fleet
//! heard at a window in Budapest that looks south-west. None of it was
//! received.

use std::time::{Duration, Instant};

use crate::engine::view::satellite::Satellite;
use crate::signal::castaway::testing::{Fleet, Listener};
use crate::signal::castaway::worker::testing::night;
use crate::signal::castaway::{Call, Span};
use crate::state::SdrMetrics;

/// The moment a sample is of, held for the panels while this lives.
pub(crate) struct Clock;

impl Drop for Clock {
    fn drop(&mut self) {
        super::CLOCK.with(|c| c.set(None));
    }
}

/// A window to 220 degrees, over a roof 15 degrees high.
fn window(bearing: f64, elevation: f64) -> f64 {
    let off = ((bearing - 220.0 + 540.0) % 360.0 - 180.0).abs();
    if off < 70.0 && elevation > 15.0 {
        0.9
    } else {
        0.02
    }
}

/// The state `hours` after it knew nothing.
pub(crate) fn after(hours: f64) -> (SdrMetrics, Clock) {
    heard(hours, window)
}

fn heard(hours: f64, open: fn(f64, f64) -> f64) -> (SdrMetrics, Clock) {
    let fleet = Fleet::new(6);
    let listener = Listener {
        fleet: &fleet,
        place: (47.497, 19.04),
        crystal: |t| 1.5 + 0.1 * (t / 9000.0).sin(),
        open,
        seed: 3,
    };
    let to = hours * 3600.0;
    of(&listener.calls(0.0, to), &[Span { from: 0.0, to }], to)
}

/// The state after `calls`, at `t`, with a few places worked out before.
pub(crate) fn of(calls: &[Call], spans: &[Span], t: f64) -> (SdrMetrics, Clock) {
    let mut m = SdrMetrics::fixture().streaming();
    m.radio.frequency = crate::signal::castaway::worker::centre_hz(2.5e6);
    m.radio.config_sample_rate = 2.5e6;
    // Asked after a quarter of an hour, then each time the night has doubled.
    let mut asked = vec![900.0];
    while asked[asked.len() - 1] * 2.0 < t {
        asked.push(asked[asked.len() - 1] * 2.0);
    }
    // And before any satellite that is up now rose, so its pass was foretold.
    asked.push(t - 1200.0);
    asked.retain(|a| (900.0..t).contains(a));
    asked.sort_by(f64::total_cmp);
    asked.dedup();
    asked.push(t);
    m.castaway = night(calls, spans, &asked);
    let origin = m.castaway.origin.unwrap_or_else(Instant::now);
    super::CLOCK.with(|c| c.set(Some(origin + Duration::from_secs_f64(t))));
    (m, Clock)
}

/// The satellites have told the time: 21:14:07 on a day in January 2027 at the
/// sample's moment, and this computer's clock is `behind_s` of it.
pub(crate) fn tell(m: &mut SdrMetrics, behind_s: f64) {
    let t = m.castaway.time(super::now()).unwrap_or(0.0);
    let zero = 1_800_134_047.5 - t;
    m.castaway.telling.wall_off_s = Some(zero - behind_s);
    m.castaway.telling.clock = Some(Ok(crate::signal::castaway::time::Clock {
        zero,
        within_s: 0.099,
        last: t - 12.5,
        satellite: 46,
        frames: 3,
    }));
}

/// The first satellite of `m` that is `so`.
pub(crate) fn one(m: &SdrMetrics, so: impl Fn(&Satellite) -> bool) -> u8 {
    find(m, so).expect("a satellite like that")
}

fn find(m: &SdrMetrics, so: impl Fn(&Satellite) -> bool) -> Option<u8> {
    let c = &m.castaway;
    let of = |n: &u8| crate::engine::view::satellite::of(c, *n, super::now());
    c.last_heard.keys().copied().find(|n| so(&of(n)))
}

/// On a roof with nothing round it, then or some minutes later, with a
/// satellite followed that is up, was foretold and has been heard for long
/// enough to say how late it is.
pub(crate) fn following(hours: f64) -> (SdrMetrics, Clock) {
    for later in 0..20 {
        let (mut m, clock) = heard(hours + 0.05 * f64::from(later), |_, _| 0.9);
        let n = find(&m, |s| {
            s.now.value().is_some()
                && s.late.value().is_some()
                && s.pass.value().is_some_and(|p| p.sets_in_s > 60.0)
        });
        if n.is_some() {
            m.castaway.view.selected = n;
            return (m, clock);
        }
        // The next one's moment is not to be let go by this one's end.
        drop(clock);
    }
    panic!("nobody to follow");
}
