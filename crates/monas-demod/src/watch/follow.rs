// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Where the listener goes next: to whoever talks, after waiting for the
//! reply on the channel it is on.
//!
//! **A conversation is waited for.** On a walkie-talkie the answer comes a
//! breath after the question, so the channel just heard is held for
//! [`REPLY_HOLD_S`] before another may take the listener. Of two channels
//! opening, the one that opened first wins; a tie goes to the channel that
//! weighs more where the caller gives weights (an airport's tower before its
//! ground), then to the stronger;
//! a skipped channel is never followed, and a skipped channel being
//! listened to is not held for its reply.

use std::collections::BTreeSet;

use super::Tracker;

/// How long the channel just heard is held for its reply, seconds.
pub const REPLY_HOLD_S: f64 = 5.0;

/// Whether the listener follows whoever talks or stays where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FollowMode {
    /// To whoever talks, after the reply hold.
    #[default]
    Follow,
    /// Nowhere: the listener stays where it is, and the band is still logged.
    Lock,
}

/// The channel the listener should move to at `now_s`, or None to stay.
/// `weights` ranks channels opening at once, by index; empty, or short, is
/// all alike.
pub fn next_channel(
    tracker: &Tracker,
    listened: Option<usize>,
    mode: FollowMode,
    skipped: &BTreeSet<usize>,
    weights: &[u32],
    now_s: f64,
) -> Option<usize> {
    if mode == FollowMode::Lock {
        return None;
    }
    let open = tracker.open();
    if let Some(l) = listened.filter(|l| !skipped.contains(l)) {
        if open.iter().any(|&(ch, _, _)| ch == l) {
            return None;
        }
        if tracker
            .last_end_s(l)
            .is_some_and(|end| now_s - end < REPLY_HOLD_S)
        {
            return None;
        }
    }
    open.into_iter()
        .filter(|(ch, _, _)| Some(*ch) != listened && !skipped.contains(ch))
        .min_by(|a, b| {
            let w = |ch: usize| weights.get(ch).copied().unwrap_or(0);
            a.1.total_cmp(&b.1)
                .then(w(b.0).cmp(&w(a.0)))
                .then(b.2.total_cmp(&a.2))
        })
        .map(|(ch, _, _)| ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::{ChannelPower, Levels, Tracker};

    fn push(t: &mut Tracker, at: f64, on: &[(usize, f64)]) {
        let mut ch = vec![
            Some(ChannelPower {
                dbfs: -100.0,
                snr_db: 0.0
            });
            16
        ];
        for &(c, db) in on {
            ch[c] = Some(ChannelPower {
                dbfs: db - 100.0,
                snr_db: db,
            });
        }
        let l = Levels {
            channels: ch,
            spectrum_dbfs: Vec::new(),
            floor_dbfs: -100.0,
        };
        t.push(&l, at, false, 12.0);
    }

    fn none() -> BTreeSet<usize> {
        BTreeSet::new()
    }

    #[test]
    fn it_moves_to_a_channel_that_opens_while_the_listened_one_is_quiet() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(5, 25.0)]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Follow, &none(), &[], 0.0),
            Some(5)
        );
        assert_eq!(
            next_channel(&t, None, FollowMode::Follow, &none(), &[], 0.0),
            Some(5)
        );
    }

    #[test]
    fn it_waits_five_seconds_for_the_reply() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(2, 25.0)]);
        push(&mut t, 1.0, &[]);
        push(&mut t, 5.0, &[(7, 25.0)]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Follow, &none(), &[], 5.0),
            None
        );
        push(&mut t, 6.1, &[(7, 25.0)]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Follow, &none(), &[], 6.1),
            Some(7)
        );
    }

    #[test]
    fn it_stays_while_the_listened_channel_talks() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(2, 25.0)]);
        push(&mut t, 1.0, &[(2, 25.0), (9, 30.0)]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Follow, &none(), &[], 1.0),
            None
        );
    }

    #[test]
    fn of_two_openings_the_first_wins_and_a_tie_goes_to_the_stronger() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(4, 20.0)]);
        push(&mut t, 0.1, &[(4, 20.0), (8, 35.0)]);
        assert_eq!(
            next_channel(&t, None, FollowMode::Follow, &none(), &[], 0.1),
            Some(4)
        );
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(4, 20.0), (8, 35.0)]);
        assert_eq!(
            next_channel(&t, None, FollowMode::Follow, &none(), &[], 0.0),
            Some(8)
        );
    }

    #[test]
    fn a_tie_in_time_goes_to_the_heavier_role_before_the_stronger() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(3, 35.0), (5, 20.0)]);
        let mut weights = vec![1; 16];
        weights[5] = 5;
        assert_eq!(
            next_channel(&t, None, FollowMode::Follow, &none(), &weights, 0.0),
            Some(5)
        );
    }

    #[test]
    fn a_skipped_channel_is_never_followed() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(15, 25.0)]);
        let skip = BTreeSet::from([15]);
        assert_eq!(
            next_channel(&t, None, FollowMode::Follow, &skip, &[], 0.0),
            None
        );
    }

    #[test]
    fn a_skipped_listened_channel_is_left_at_the_next_opening() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(2, 25.0)]);
        push(&mut t, 1.0, &[(2, 25.0), (6, 25.0)]);
        let skip = BTreeSet::from([2]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Follow, &skip, &[], 1.0),
            Some(6)
        );
    }

    #[test]
    fn locked_it_never_moves() {
        let mut t = Tracker::new(16);
        push(&mut t, 0.0, &[(5, 25.0)]);
        assert_eq!(
            next_channel(&t, Some(2), FollowMode::Lock, &none(), &[], 30.0),
            None
        );
    }
}
