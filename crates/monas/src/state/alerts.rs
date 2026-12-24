// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Every alert heard on NOAA Weather Radio's channels, each with the message
//! read after it, kept for as long as the program runs, so it can be played
//! again.
//!
//! In memory only, and behind its own lock beside the state, for the reasons
//! [`crate::state::overs`] gives.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::signal::same::receive::Message;
use crate::signal::watch::LANE_AUDIO_HZ;

/// The most sound kept, bytes: over an hour of messages. Past it the oldest
/// alert goes first.
pub const CEILING_BYTES: usize = 64 * 1024 * 1024;

/// How an alert's sound came to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertEnd {
    /// The end of message was heard.
    Heard,
    /// It was not, in the longest a message lasts.
    Missed,
    /// Another alert began on the channel.
    Next,
    /// The channel was left.
    Left,
}

/// What is known of one alert, on the channel it was heard on.
#[derive(Clone, Debug, PartialEq)]
pub struct AlertMeta {
    pub id: u64,
    /// Its channel, Hz, and the channel's index on the band.
    pub hz: u64,
    pub channel: usize,
    /// When its first header began, Unix seconds by the host's clock.
    pub heard_s: f64,
    /// What the header said; None for one that could not be read.
    pub message: Option<Message>,
    /// The copies of the header heard by when it was given.
    pub copies: u8,
    /// None while its sound is still coming.
    pub end: Option<AlertEnd>,
    /// Whether the stream broke while it lasted.
    pub gap: bool,
    /// The sound kept, seconds.
    pub sound_s: f64,
}

/// The session's alerts. See the module comment.
#[derive(Debug)]
pub struct AlertStore {
    ceiling: usize,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    next_id: u64,
    kept: VecDeque<(AlertMeta, Vec<i16>)>,
}

impl Default for AlertStore {
    fn default() -> Self {
        Self::with_ceiling(CEILING_BYTES)
    }
}

impl AlertStore {
    /// A store that keeps at most `ceiling` bytes of sound.
    pub fn with_ceiling(ceiling: usize) -> Self {
        Self {
            ceiling,
            inner: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn with(&self, id: u64, f: impl FnOnce(&mut AlertMeta, &mut Vec<i16>)) {
        if let Some((meta, sound)) = self.lock().kept.iter_mut().find(|(m, _)| m.id == id) {
            f(meta, sound);
            meta.sound_s = sound.len() as f64 / LANE_AUDIO_HZ;
        }
    }

    /// A new alert; its id. A header not read has no `message`.
    pub fn begin(
        &self,
        channel: usize,
        hz: u64,
        heard_s: f64,
        message: Option<Message>,
        copies: u8,
    ) -> u64 {
        let mut i = self.lock();
        let id = i.next_id;
        i.next_id += 1;
        i.kept.push_back((
            AlertMeta {
                id,
                hz,
                channel,
                heard_s,
                message,
                copies,
                end: None,
                gap: false,
                sound_s: 0.0,
            },
            Vec::new(),
        ));
        id
    }

    /// More of an alert's sound.
    pub fn append(&self, id: u64, sound: &[f32]) {
        self.with(id, |_, kept| {
            kept.extend(
                sound
                    .iter()
                    .map(|&v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16),
            );
        });
        let mut i = self.lock();
        while i.kept.len() > 1
            && i.kept.iter().map(|(_, s)| 2 * s.len()).sum::<usize>() > self.ceiling
        {
            i.kept.pop_front();
        }
    }

    /// The stream broke in an alert.
    pub fn broke(&self, id: u64) {
        self.with(id, |m, _| m.gap = true);
    }

    /// An alert ended, the last `extra` samples of its sound not its own.
    pub fn end(&self, id: u64, end: AlertEnd, extra: usize) {
        self.with(id, |m, sound| {
            m.end = Some(end);
            sound.truncate(sound.len().saturating_sub(extra));
        });
    }

    /// Every alert kept, newest first.
    pub fn list(&self) -> Vec<AlertMeta> {
        let i = self.lock();
        i.kept.iter().rev().map(|(m, _)| m.clone()).collect()
    }

    /// An alert's sound so far, at the lanes' rate; None for one not kept.
    pub fn audio(&self, id: u64) -> Option<Arc<[i16]>> {
        self.audio_from(id, 0)
    }

    /// The same from sample `at` on, for whoever has played that far.
    pub fn audio_from(&self, id: u64, at: usize) -> Option<Arc<[i16]>> {
        let i = self.lock();
        let (_, sound) = i.kept.iter().find(|(m, _)| m.id == id)?;
        Some(Arc::from(sound.get(at..).unwrap_or_default()))
    }

    /// How long an alert's sound is so far, seconds, and whether more of it
    /// is coming; None for one not kept.
    pub fn length(&self, id: u64) -> Option<(f64, bool)> {
        let i = self.lock();
        let (m, _) = i.kept.iter().find(|(m, _)| m.id == id)?;
        Some((m.sound_s, m.end.is_none()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_ceiling_the_oldest_goes_and_the_newest_never() {
        let s = AlertStore::with_ceiling(1_000);
        let ids: Vec<u64> = (0..3)
            .map(|c| s.begin(c, 162_400_000, 0.0, None, 1))
            .collect();
        s.append(ids[0], &[0.5; 300]);
        s.append(ids[1], &[0.5; 300]);
        let kept = |s: &AlertStore| s.list().iter().map(|m| m.id).collect::<Vec<_>>();
        assert_eq!(kept(&s), [ids[2], ids[1]]);
        s.append(ids[2], &[0.5; 900]);
        assert_eq!(kept(&s), [ids[2]]);
        assert!(s.audio(ids[0]).is_none());
    }

    #[test]
    fn an_end_takes_off_what_was_not_the_messages() {
        let s = AlertStore::default();
        let id = s.begin(3, 162_475_000, 0.0, None, 1);
        s.append(id, &[0.1; 8_000]);
        s.end(id, AlertEnd::Heard, 2_000);
        let m = &s.list()[0];
        assert_eq!((m.end, m.sound_s), (Some(AlertEnd::Heard), 0.75));
        assert_eq!(s.audio(id).unwrap().len(), 6_000);
    }
}
