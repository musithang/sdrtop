// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Made-up nights for the panels' tests and their renders: a made-up fleet
//! heard at a window in Budapest that looks south-west. None of it was
//! received.

use std::time::{Duration, Instant};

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
    let fleet = Fleet::new(6);
    let listener = Listener {
        fleet: &fleet,
        place: (47.497, 19.04),
        crystal: |t| 1.5 + 0.1 * (t / 9000.0).sin(),
        open: window,
        seed: 3,
    };
    let to = hours * 3600.0;
    of(&listener.calls(0.0, to), &[Span { from: 0.0, to }], to)
}

/// The state after `calls`, at `t`, with a few places worked out before.
pub(crate) fn of(calls: &[Call], spans: &[Span], t: f64) -> (SdrMetrics, Clock) {
    let mut m = SdrMetrics::fixture().streaming();
    m.radio.frequency = crate::signal::castaway::worker::CENTRE_HZ;
    m.radio.config_sample_rate = 2.5e6;
    // Asked after a quarter of an hour, then each time the night has doubled.
    let mut asked = vec![900.0];
    while asked[asked.len() - 1] * 2.0 < t {
        asked.push(asked[asked.len() - 1] * 2.0);
    }
    asked.retain(|a| *a < t);
    asked.push(t);
    m.castaway = night(calls, spans, &asked);
    let origin = m.castaway.origin.unwrap_or_else(Instant::now);
    super::CLOCK.with(|c| c.set(Some(origin + Duration::from_secs_f64(t))));
    (m, Clock)
}
