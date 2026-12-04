// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! A band's overs, each from the moment its channel opened to the moment it
//! closed, joined into conversations.
//!
//! **Times are given, never read.** Each push says when its levels were
//! measured, from the samples' own count, so the tracker runs the same on
//! a recording as on the air, and its tests need no clock.
//!
//! **A channel opens at the squelch's margin and closes [`CLOSE_BELOW_DB`]
//! under it**, so a voice that dips between words is one over, not ten.
//! **A break in the feed marks the overs it fell in**: it neither ends them
//! (the break is not silence) nor joins two (nobody knows what it held).

use std::collections::VecDeque;

use super::Levels;

/// Overs on one channel closer than this are one conversation, seconds.
pub const CONVERSATION_GAP_S: f64 = 30.0;
/// The conversations kept, newest last.
pub const MAX_CALLS: usize = 500;
/// How far under the opening margin a channel must fall to close, dB.
pub const CLOSE_BELOW_DB: f64 = 3.0;

/// One press of a handheld's button, as the band showed it.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    pub channel: usize,
    pub start_s: f64,
    /// None while it lasts.
    pub end_s: Option<f64>,
    /// Its strongest level over the band's floor, dB.
    pub peak_db: f64,
    /// Whether the listener was on its channel while it lasted.
    pub heard: bool,
    /// Its CTCSS tone, where the listener measured one.
    pub tone_hz: Option<f32>,
    /// Whether the feed broke while it lasted.
    pub gap: bool,
}

/// Overs on one channel, each within [`CONVERSATION_GAP_S`] of the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub channel: usize,
    pub overs: Vec<Over>,
}

impl Call {
    pub fn start_s(&self) -> f64 {
        self.overs[0].start_s
    }

    /// None while its last over lasts.
    pub fn end_s(&self) -> Option<f64> {
        self.overs.last().and_then(|o| o.end_s)
    }

    pub fn peak_db(&self) -> f64 {
        self.overs
            .iter()
            .map(|o| o.peak_db)
            .fold(f64::MIN, f64::max)
    }

    /// Whether every over was heard.
    pub fn heard(&self) -> bool {
        self.overs.iter().all(|o| o.heard)
    }

    /// The first tone measured in it.
    pub fn tone_hz(&self) -> Option<f32> {
        self.overs.iter().find_map(|o| o.tone_hz)
    }

    pub fn gap(&self) -> bool {
        self.overs.iter().any(|o| o.gap)
    }
}

/// Where each channel stands, and the log.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    /// Per channel: its level when last measured, while it is open.
    open: Vec<Option<f64>>,
    calls: VecDeque<Call>,
}

impl Tracker {
    pub fn new(channels: usize) -> Self {
        Self {
            open: vec![None; channels],
            calls: VecDeque::new(),
        }
    }

    /// The levels measured at `at_s`; `gap` when the feed broke since the
    /// last; `open_db` the margin a channel opens at.
    pub fn push(&mut self, levels: &Levels, at_s: f64, gap: bool, open_db: f64) {
        for (ch, level) in levels.channels.iter().enumerate().take(self.open.len()) {
            let Some(level) = level else {
                continue;
            };
            let snr = level.snr_db;
            match self.open[ch] {
                None if snr >= open_db => {
                    self.open[ch] = Some(snr);
                    self.start(ch, at_s, snr);
                }
                Some(_) if snr < open_db - CLOSE_BELOW_DB => {
                    if let Some(o) = self.live_mut(ch) {
                        o.end_s = Some(at_s);
                    }
                    self.open[ch] = None;
                }
                Some(_) => {
                    self.open[ch] = Some(snr);
                    if let Some(o) = self.live_mut(ch) {
                        o.peak_db = o.peak_db.max(snr);
                    }
                }
                None => {}
            }
        }
        if gap {
            for ch in 0..self.open.len() {
                if let Some(o) = self.live_mut(ch) {
                    o.gap = true;
                }
            }
        }
    }

    /// The listener is on `channel` (None: on none of the band's), and
    /// measured `tone_hz` there.
    pub fn note_listened(&mut self, channel: Option<usize>, tone_hz: Option<f32>) {
        let Some(ch) = channel else {
            return;
        };
        if let Some(o) = self.live_mut(ch) {
            o.heard = true;
            if o.tone_hz.is_none() {
                o.tone_hz = tone_hz;
            }
        }
    }

    /// The channels open now: each with when its over began and its level.
    pub fn open(&self) -> Vec<(usize, f64, f64)> {
        self.open
            .iter()
            .enumerate()
            .filter_map(|(ch, snr)| {
                let snr = (*snr)?;
                let start = self.last_on(ch)?.overs.last()?.start_s;
                Some((ch, start, snr))
            })
            .collect()
    }

    /// The conversations, oldest first.
    pub fn calls(&self) -> &VecDeque<Call> {
        &self.calls
    }

    /// When the last over on `channel` ended; None while one lasts, or if
    /// none was ever heard there.
    pub fn last_end_s(&self, channel: usize) -> Option<f64> {
        self.last_on(channel)?.end_s()
    }

    fn start(&mut self, ch: usize, at_s: f64, snr: f64) {
        let over = Over {
            channel: ch,
            start_s: at_s,
            end_s: None,
            peak_db: snr,
            heard: false,
            tone_hz: None,
            gap: false,
        };
        let joins = self
            .last_on(ch)
            .and_then(Call::end_s)
            .is_some_and(|end| at_s - end < CONVERSATION_GAP_S);
        if joins {
            if let Some(c) = self.calls.iter_mut().rev().find(|c| c.channel == ch) {
                c.overs.push(over);
            }
            return;
        }
        self.calls.push_back(Call {
            channel: ch,
            overs: vec![over],
        });
        while self.calls.len() > MAX_CALLS {
            self.calls.pop_front();
        }
    }

    fn last_on(&self, ch: usize) -> Option<&Call> {
        self.calls.iter().rev().find(|c| c.channel == ch)
    }

    fn live_mut(&mut self, ch: usize) -> Option<&mut Over> {
        self.open[ch]?;
        self.calls
            .iter_mut()
            .rev()
            .find(|c| c.channel == ch)?
            .overs
            .last_mut()
            .filter(|o| o.end_s.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::{ChannelPower, Levels};

    const STEP: f64 = 0.1;

    fn levels(snr: &[Option<f64>]) -> Levels {
        Levels {
            channels: snr
                .iter()
                .map(|s| {
                    s.map(|snr_db| ChannelPower {
                        dbfs: snr_db - 100.0,
                        snr_db,
                    })
                })
                .collect(),
            spectrum_dbfs: Vec::new(),
            floor_dbfs: -100.0,
        }
    }

    /// Channel `ch` at `db` from `from` to `to` seconds, every other channel
    /// quiet, pushed every [`STEP`] from `t0` to `t1`.
    fn key(t: &mut Tracker, ch: usize, db: f64, from: f64, to: f64, t0: f64, t1: f64) {
        let mut s = t0;
        while s < t1 {
            let mut snr = vec![Some(0.0); 16];
            if s >= from && s < to {
                snr[ch] = Some(db);
            }
            t.push(&levels(&snr), s, false, 12.0);
            s += STEP;
        }
    }

    #[test]
    fn an_over_lasts_from_open_to_close() {
        let mut t = Tracker::new(16);
        key(&mut t, 2, 30.0, 10.0, 18.0, 0.0, 25.0);
        assert_eq!(t.calls().len(), 1);
        let c = &t.calls()[0];
        assert_eq!(c.channel, 2);
        assert_eq!(c.overs.len(), 1);
        assert!((c.start_s() - 10.0).abs() <= STEP, "{}", c.start_s());
        assert!((c.end_s().unwrap() - 18.0).abs() <= STEP, "{:?}", c.end_s());
        assert_eq!(c.peak_db(), 30.0);
    }

    #[test]
    fn it_closes_only_under_the_margin_less_three_db() {
        let mut t = Tracker::new(16);
        let mut snr = vec![Some(0.0); 16];
        snr[4] = Some(13.0);
        t.push(&levels(&snr), 0.0, false, 12.0);
        snr[4] = Some(10.0);
        t.push(&levels(&snr), 0.1, false, 12.0);
        assert_eq!(t.open().len(), 1, "10 dB is over 12 less 3");
        snr[4] = Some(8.0);
        t.push(&levels(&snr), 0.2, false, 12.0);
        assert!(t.open().is_empty());
    }

    #[test]
    fn overs_under_thirty_seconds_apart_are_one_call() {
        let mut t = Tracker::new(16);
        key(&mut t, 0, 25.0, 0.0, 8.0, 0.0, 19.9);
        key(&mut t, 0, 25.0, 20.0, 28.0, 19.9, 44.9);
        key(&mut t, 0, 25.0, 45.0, 50.0, 44.9, 89.9);
        assert_eq!(t.calls().len(), 1);
        assert_eq!(t.calls()[0].overs.len(), 3);
        key(&mut t, 0, 25.0, 90.0, 95.0, 89.9, 99.9);
        assert_eq!(t.calls().len(), 2);
    }

    #[test]
    fn a_gap_in_the_feed_marks_the_over_and_neither_splits_nor_joins_it() {
        let mut t = Tracker::new(16);
        let mut snr = vec![Some(0.0); 16];
        snr[1] = Some(20.0);
        t.push(&levels(&snr), 0.0, false, 12.0);
        t.push(&levels(&snr), 0.1, true, 12.0);
        t.push(&levels(&snr), 0.2, false, 12.0);
        snr[1] = Some(0.0);
        t.push(&levels(&snr), 0.3, false, 12.0);
        assert_eq!(t.calls().len(), 1);
        assert_eq!(t.calls()[0].overs.len(), 1);
        assert!(t.calls()[0].overs[0].gap);
    }

    #[test]
    fn the_listened_channel_is_heard_with_its_tone() {
        let mut t = Tracker::new(16);
        let mut snr = vec![Some(0.0); 16];
        snr[2] = Some(25.0);
        snr[6] = Some(25.0);
        t.push(&levels(&snr), 0.0, false, 12.0);
        t.note_listened(Some(2), Some(88.5));
        let on = |ch: usize| t.calls().iter().find(|c| c.channel == ch).unwrap();
        assert!(on(2).heard());
        assert_eq!(on(2).tone_hz(), Some(88.5));
        assert!(!on(6).heard());
        assert_eq!(on(6).tone_hz(), None);
    }

    #[test]
    fn the_log_keeps_the_last_five_hundred() {
        let mut t = Tracker::new(16);
        let mut s = 0.0;
        for _ in 0..600 {
            key(&mut t, 0, 25.0, s, s + 1.0, s, s + 40.0);
            s += 40.0;
        }
        assert_eq!(t.calls().len(), MAX_CALLS);
        assert!(t.calls()[0].start_s() >= 100.0 * 40.0 - STEP);
    }

    #[test]
    fn an_absent_channel_neither_opens_nor_closes() {
        let mut t = Tracker::new(16);
        let mut snr = vec![Some(0.0); 16];
        snr[3] = Some(25.0);
        t.push(&levels(&snr), 0.0, false, 12.0);
        let gone = vec![None; 16];
        t.push(&levels(&gone), 0.1, false, 12.0);
        assert_eq!(t.open().len(), 1);
        let mut later = vec![None; 16];
        later[5] = None;
        t.push(&levels(&later), 0.2, false, 12.0);
        assert_eq!(t.calls().len(), 1);
    }
}
