// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The listened frequency's last two minutes of sound, so what was just
//! said can be played again.
//!
//! **In memory only, never on disk**, as the overs are: nothing here writes
//! a file, and a retune forgets it.
//!
//! **Behind its own lock, beside the state.** The state is copied whole for
//! every frame drawn, so the sound never sits in it: the state holds an
//! `Arc` of this ring. A playback plays a clip cut from it, so the ring can
//! go on filling, or be emptied by a retune, while the clip plays.
//!
//! **Times are the listen feed's own** (seconds of the stream, the end of
//! the sound pushed), so a stretch the feed lost is kept as silence of its
//! length and what was said stays where it was said.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::signal::watch::LANE_AUDIO_HZ;

/// How much is kept, seconds.
pub const EARLIER_S: f64 = 120.0;
/// A gap in the feed shorter than this is the rate converter's own
/// rounding, not sound lost, and is not filled, seconds.
const LOST_FROM_S: f64 = 0.02;

/// The ring. See the module comment.
#[derive(Debug, Default)]
pub struct EarlierRing {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The frequency the sound is of.
    hz: Option<u64>,
    sound: VecDeque<i16>,
    /// Where the sound ends, seconds of the feed.
    end_s: Option<f64>,
    /// The last clip cut, and its id.
    clip: Option<(u64, Arc<[i16]>)>,
    next_clip: u64,
}

impl EarlierRing {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `sound` heard on `tuned_hz`, mono at [`LANE_AUDIO_HZ`], ending at
    /// `at_s` seconds of the feed. Another frequency, or a time before the
    /// last (the feed begun again), starts the ring over.
    pub fn push(&self, at_s: f64, tuned_hz: u64, sound: &[f32]) {
        let mut i = self.lock();
        let len_s = sound.len() as f64 / LANE_AUDIO_HZ;
        let restart = i.hz != Some(tuned_hz) || i.end_s.is_some_and(|e| at_s < e);
        if restart {
            i.sound.clear();
            i.end_s = None;
            i.hz = Some(tuned_hz);
        }
        if let Some(end) = i.end_s {
            let lost_s = (at_s - len_s - end).clamp(0.0, EARLIER_S);
            if lost_s >= LOST_FROM_S {
                let n = (lost_s * LANE_AUDIO_HZ).round() as usize;
                i.sound.extend(std::iter::repeat_n(0, n));
            }
        }
        i.sound.extend(
            sound
                .iter()
                .map(|&v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16),
        );
        let kept = (EARLIER_S * LANE_AUDIO_HZ) as usize;
        let extra = i.sound.len().saturating_sub(kept);
        i.sound.drain(..extra);
        i.end_s = Some(at_s);
    }

    /// What the ring holds, seconds of the feed: from its oldest to its
    /// newest; None while it holds nothing.
    pub fn span(&self) -> Option<(f64, f64)> {
        let i = self.lock();
        let end = i.end_s?;
        (!i.sound.is_empty()).then(|| (end - i.sound.len() as f64 / LANE_AUDIO_HZ, end))
    }

    /// The sound from `from_s` to `to_s`, seconds of the feed, as a clip
    /// kept until the next is cut: its id and its sound. None when the ring
    /// holds none of it.
    pub fn cut(&self, from_s: f64, to_s: f64) -> Option<(u64, Arc<[i16]>)> {
        let mut i = self.lock();
        let end = i.end_s?;
        let start = end - i.sound.len() as f64 / LANE_AUDIO_HZ;
        let at =
            |s: f64| (((s - start) * LANE_AUDIO_HZ).round().max(0.0) as usize).min(i.sound.len());
        let (a, b) = (at(from_s), at(to_s));
        if b <= a {
            return None;
        }
        let audio: Arc<[i16]> = i.sound.range(a..b).copied().collect();
        let id = i.next_clip;
        i.next_clip += 1;
        i.clip = Some((id, audio.clone()));
        Some((id, audio))
    }

    /// The clip `id`, while it is the last cut.
    pub fn clip(&self, id: u64) -> Option<Arc<[i16]>> {
        let i = self.lock();
        i.clip
            .as_ref()
            .filter(|(c, _)| *c == id)
            .map(|(_, a)| a.clone())
    }

    /// The sound held, bytes.
    pub fn bytes(&self) -> usize {
        2 * self.lock().sound.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `secs` of sound pushed a tenth of a second at a time, from `from_s`.
    fn fill(ring: &EarlierRing, hz: u64, from_s: f64, secs: f64) {
        let block = vec![0.25f32; (0.1 * LANE_AUDIO_HZ) as usize];
        for k in 1..=(secs * 10.0).round() as usize {
            ring.push(from_s + k as f64 * 0.1, hz, &block);
        }
    }

    #[test]
    fn the_ring_keeps_two_minutes() {
        let ring = EarlierRing::default();
        fill(&ring, 14_195_000, 0.0, 180.0);
        let (from, to) = ring.span().unwrap();
        assert!((to - 180.0).abs() < 1e-6 && (to - from - EARLIER_S).abs() < 1e-6);
        assert_eq!(ring.bytes(), 2 * (EARLIER_S * LANE_AUDIO_HZ) as usize);
    }

    #[test]
    fn a_retune_starts_the_ring_over() {
        let ring = EarlierRing::default();
        fill(&ring, 14_195_000, 0.0, 30.0);
        fill(&ring, 14_240_000, 30.0, 5.0);
        let (from, to) = ring.span().unwrap();
        assert!((from - 30.0).abs() < 1e-6 && (to - 35.0).abs() < 1e-6);
    }

    #[test]
    fn a_lost_stretch_is_kept_as_silence_of_its_length() {
        let ring = EarlierRing::default();
        fill(&ring, 14_195_000, 0.0, 2.0);
        fill(&ring, 14_195_000, 3.0, 2.0);
        let (from, to) = ring.span().unwrap();
        assert!((from - 0.0).abs() < 1e-6 && (to - 5.0).abs() < 1e-6);
        let (_, gap) = ring.cut(2.2, 2.8).unwrap();
        assert!(gap.iter().all(|&v| v == 0));
    }

    #[test]
    fn a_clip_outlives_the_ring_it_was_cut_from() {
        let ring = EarlierRing::default();
        fill(&ring, 14_195_000, 0.0, 20.0);
        let (id, audio) = ring.cut(5.0, 20.0).unwrap();
        assert_eq!(audio.len(), (15.0 * LANE_AUDIO_HZ) as usize);
        fill(&ring, 14_240_000, 20.0, 1.0);
        assert_eq!(ring.clip(id).map(|a| a.len()), Some(audio.len()));
        let (next, _) = ring.cut(20.5, 21.0).unwrap();
        assert_eq!(ring.clip(id), None);
        assert!(ring.clip(next).is_some());
    }

    #[test]
    fn nothing_held_cuts_nothing() {
        let ring = EarlierRing::default();
        assert_eq!(ring.span(), None);
        assert_eq!(ring.cut(0.0, 1.0), None);
    }
}
