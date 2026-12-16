// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! Every over heard on a watched desk, kept with its sound for as long as
//! the program runs, so any of them can be played again.
//!
//! **In memory only, never on disk.** Listening to air traffic is lawful in
//! many places where keeping it is not; nothing here writes a file.
//!
//! **Behind its own lock, beside the state.** The state is copied whole for
//! every frame drawn, so the sound never sits in it: the state holds an
//! `Arc` of this store, the store holds the sound, and the screen reads only
//! [`OverStore::list`], which is shared, not copied, until it changes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::signal::watch::LANE_AUDIO_HZ;

/// The most sound kept, bytes: about ten hours of three busy lanes. Past
/// it the oldest over goes first.
pub const CEILING_BYTES: usize = 512 * 1024 * 1024;

/// What is known of one over.
#[derive(Clone, Debug, PartialEq)]
pub struct OverMeta {
    pub id: u64,
    /// The desk it was heard on, by the airport's ident.
    pub desk: &'static str,
    /// Its frequency's index on the desk.
    pub channel: usize,
    /// Its channel, Hz.
    pub hz: u64,
    /// When it began and ended, seconds since the Unix epoch, so overs of
    /// one desk and the next stand on one clock; no end while it lasts.
    pub start_s: f64,
    pub end_s: Option<f64>,
    /// Its strongest level over the band's floor, dB.
    pub peak_db: f64,
    /// Whether the listener was on it live.
    pub heard: bool,
    /// Whether the feed broke, or the radio moved, while it lasted.
    pub gap: bool,
    /// The sound kept, seconds.
    pub sound_s: f64,
}

/// The session's overs. See the module comment.
#[derive(Debug)]
pub struct OverStore {
    ceiling: usize,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    next_id: u64,
    kept: VecDeque<(OverMeta, Vec<i16>)>,
    bytes: usize,
    list: Arc<Vec<OverMeta>>,
    /// The list is behind what is kept, and made again when next asked.
    stale: bool,
    dropped_any: bool,
}

impl Default for OverStore {
    fn default() -> Self {
        Self::with_ceiling(CEILING_BYTES)
    }
}

impl OverStore {
    /// A store that keeps at most `ceiling` bytes of sound.
    pub fn with_ceiling(ceiling: usize) -> Self {
        Self {
            ceiling,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new over, with the sound heard just before it; its id.
    pub fn begin(
        &self,
        desk: &'static str,
        channel: usize,
        hz: u64,
        start_s: f64,
        before: &[f32],
    ) -> u64 {
        let mut i = self.lock();
        let id = i.next_id;
        i.next_id += 1;
        let meta = OverMeta {
            id,
            desk,
            channel,
            hz,
            start_s,
            end_s: None,
            peak_db: 0.0,
            heard: false,
            gap: false,
            sound_s: 0.0,
        };
        i.kept.push_back((meta, Vec::new()));
        i.changed();
        drop(i);
        self.append(id, before);
        id
    }

    /// More of an over's sound.
    pub fn append(&self, id: u64, sound: &[f32]) {
        if sound.is_empty() {
            return;
        }
        let mut i = self.lock();
        let Some((meta, kept)) = i.kept.iter_mut().find(|(m, _)| m.id == id) else {
            return;
        };
        kept.extend(
            sound
                .iter()
                .map(|&v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16),
        );
        meta.sound_s = kept.len() as f64 / LANE_AUDIO_HZ;
        i.bytes += 2 * sound.len();
        while i.bytes > self.ceiling && i.kept.len() > 1 {
            if let Some((_, gone)) = i.kept.pop_front() {
                i.bytes -= 2 * gone.len();
                i.dropped_any = true;
            }
        }
        i.changed();
    }

    /// An over ended.
    pub fn end(&self, id: u64, end_s: f64, peak_db: f64, heard: bool, gap: bool) {
        let mut i = self.lock();
        let Some((meta, _)) = i.kept.iter_mut().find(|(m, _)| m.id == id) else {
            return;
        };
        meta.end_s = Some(end_s);
        meta.peak_db = peak_db;
        meta.heard = heard;
        meta.gap = gap;
        i.changed();
    }

    /// Every over kept, newest first; the same `Arc` until one changes.
    pub fn list(&self) -> Arc<Vec<OverMeta>> {
        let mut i = self.lock();
        if i.stale {
            i.list = Arc::new(i.kept.iter().rev().map(|(m, _)| m.clone()).collect());
            i.stale = false;
        }
        i.list.clone()
    }

    /// An over's sound so far, at the lanes' rate; None for one not kept.
    pub fn audio(&self, id: u64) -> Option<Arc<[i16]>> {
        let i = self.lock();
        i.kept
            .iter()
            .find(|(m, _)| m.id == id)
            .map(|(_, a)| Arc::from(a.as_slice()))
    }

    /// When the oldest over kept began, once the ceiling has dropped any;
    /// None while every over of the session is kept.
    pub fn remembered_from(&self) -> Option<f64> {
        let i = self.lock();
        if !i.dropped_any {
            return None;
        }
        i.kept.front().map(|(m, _)| m.start_s)
    }
}

impl Inner {
    /// Something kept changed: the list is made again when next asked, not
    /// at every piece of sound.
    fn changed(&mut self) {
        self.stale = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_over_keeps_its_sound_and_what_is_known_of_it() {
        let s = OverStore::default();
        let id = s.begin("LOWW", 3, 119_400_000, 10.0, &[0.5; 4]);
        s.append(id, &[-0.25; 6]);
        let open = &s.list()[0];
        assert_eq!((open.id, open.channel, open.end_s), (id, 3, None));
        s.end(id, 12.0, 28.0, true, false);
        let a = s.audio(id).expect("kept");
        assert_eq!(a.len(), 10);
        assert_eq!(a[0], (0.5 * 32767.0f32).round() as i16);
        let m = &s.list()[0];
        assert_eq!(
            (m.end_s, m.peak_db, m.heard, m.gap),
            (Some(12.0), 28.0, true, false)
        );
        assert!((m.sound_s - 10.0 / 8_000.0).abs() < 1e-9);
    }

    #[test]
    fn the_ceiling_drops_the_oldest_first() {
        // Room for 3000 samples.
        let s = OverStore::with_ceiling(6_000);
        let mut ids = Vec::new();
        for k in 0..4 {
            let id = s.begin("LOWW", 0, 119_400_000, k as f64, &[]);
            s.append(id, &[0.1; 1_000]);
            s.end(id, k as f64 + 0.5, 20.0, false, false);
            ids.push(id);
        }
        assert!(s.audio(ids[0]).is_none());
        assert!(s.audio(ids[3]).is_some());
        assert_eq!(s.list().len(), 3);
        assert_eq!(s.remembered_from(), Some(1.0));
    }

    #[test]
    fn nothing_dropped_remembers_the_whole_session() {
        let s = OverStore::default();
        let id = s.begin("LOWW", 0, 119_400_000, 0.0, &[]);
        s.end(id, 1.0, 20.0, false, false);
        assert_eq!(s.remembered_from(), None);
    }

    #[test]
    fn the_list_is_newest_first_and_cheap() {
        let s = OverStore::default();
        let a = s.begin("LOWW", 0, 119_400_000, 1.0, &[]);
        let b = s.begin("LOWW", 1, 121_600_000, 2.0, &[]);
        let one = s.list();
        assert_eq!(one.iter().map(|m| m.id).collect::<Vec<_>>(), [b, a]);
        assert!(Arc::ptr_eq(&one, &s.list()));
        s.append(a, &[0.1; 8]);
        assert!(!Arc::ptr_eq(&one, &s.list()));
    }

    #[test]
    fn an_unknown_id_is_nothing() {
        let s = OverStore::default();
        s.append(42, &[0.1]);
        s.end(42, 1.0, 1.0, false, false);
        assert!(s.audio(42).is_none() && s.list().is_empty());
    }
}
