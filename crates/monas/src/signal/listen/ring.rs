// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sound between the worker and its sink.
//!
//! **A target latency, held.** The sink starts playing once the ring holds
//! [`TARGET_S`] of sound, and the worker's clock follower keeps it there. A
//! sink that finds it empty plays silence for what is missing, counts an
//! underrun, and waits for the target again, so one short stall does not
//! become a stutter. A ring past [`CAPACITY_S`] drops its oldest sound back to
//! the target and counts an overrun.
//!
//! **The fill is measured over time.** It jumps up at each push and down at
//! each pull, and read at either moment it is a sample of a sawtooth whose
//! phase drifts as the two block sizes beat, which reads as a slow swing that
//! is not there. So the ring keeps the fill's integral over time, and each
//! push reports its mean since the push before.
//!
//! **Nobody listening is not a fault.** Until a sink pulls, and once none has
//! for [`TAKEN_WITHIN`], the ring keeps only the newest target's worth and
//! counts nothing: sound nobody asked for did not overrun anything.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The rate every sink is given, Hz.
pub const RATE_HZ: f64 = 48_000.0;
/// The sound held ahead of the sink, seconds.
pub const TARGET_S: f64 = 0.15;
/// The most held before the oldest is dropped, seconds.
pub const CAPACITY_S: f64 = 0.5;
/// How long after its last pull a sink still counts as taking the sound.
pub const TAKEN_WITHIN: Duration = Duration::from_millis(500);

/// Where the ring stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RingCount {
    /// Frames waiting.
    pub fill: usize,
    /// The fill's mean over time since the push before this one, frames;
    /// None from anything but a push, or on the first.
    pub mean_fill: Option<f64>,
    pub underruns: u64,
    pub overruns: u64,
    /// Whether a sink has pulled within [`TAKEN_WITHIN`].
    pub taken: bool,
    /// Whether the sink is playing the sound, rather than silence while the
    /// ring fills to its target. Only then does the fill say anything about
    /// the sink's clock.
    pub primed: bool,
}

/// Stereo frames at [`RATE_HZ`], from the worker to one sink.
pub struct SoundRing {
    inner: Mutex<Inner>,
    target: usize,
    capacity: usize,
}

struct Inner {
    frames: VecDeque<[f32; 2]>,
    /// Whether the sink is playing, rather than waiting for the target.
    primed: bool,
    last_pull: Option<Instant>,
    underruns: u64,
    overruns: u64,
    /// The fill's integral since `window_from`, frame-seconds, and the last
    /// moment it was brought up to date.
    area: f64,
    window_from: Option<Instant>,
    touched: Option<Instant>,
}

impl Default for SoundRing {
    fn default() -> Self {
        Self::new()
    }
}

impl SoundRing {
    pub fn new() -> Self {
        let capacity = (CAPACITY_S * RATE_HZ) as usize;
        Self {
            inner: Mutex::new(Inner {
                frames: VecDeque::with_capacity(capacity),
                primed: false,
                last_pull: None,
                underruns: 0,
                overruns: 0,
                area: 0.0,
                window_from: None,
                touched: None,
            }),
            target: (TARGET_S * RATE_HZ) as usize,
            capacity,
        }
    }

    /// The fill the ring is held at, frames.
    pub fn target_frames(&self) -> usize {
        self.target
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Add the worker's next sound, left and right, at `now`.
    pub fn push(&self, left: &[f32], right: &[f32], now: Instant) -> RingCount {
        let mut r = self.lock();
        r.integrate(now);
        let mean_fill = r.window_from.and_then(|from| {
            let span = now.saturating_duration_since(from).as_secs_f64();
            (span > 0.0).then(|| r.area / span)
        });
        r.area = 0.0;
        r.window_from = Some(now);
        let taken = r.taken(now);
        r.frames
            .extend(left.iter().zip(right).map(|(&l, &r)| [l, r]));
        let keep = if taken {
            if r.frames.len() > self.capacity {
                r.overruns += 1;
                self.target
            } else {
                usize::MAX
            }
        } else {
            self.target
        };
        if r.frames.len() > keep {
            let over = r.frames.len() - keep;
            r.frames.drain(..over);
        }
        RingCount {
            mean_fill,
            ..r.count(now)
        }
    }

    /// Fill `out`, interleaved left and right, at `now`: silence while the
    /// ring waits for its target, the sound once it holds it.
    pub fn pull(&self, out: &mut [f32], now: Instant) -> RingCount {
        let mut r = self.lock();
        r.integrate(now);
        r.last_pull = Some(now);
        if !r.primed && r.frames.len() >= self.target {
            r.primed = true;
        }
        let mut written = 0;
        if r.primed {
            for frame in out.as_chunks_mut::<2>().0 {
                match r.frames.pop_front() {
                    Some([left, right]) => {
                        frame[0] = left;
                        frame[1] = right;
                        written += 2;
                    }
                    None => break,
                }
            }
            if written < out.len() - out.len() % 2 {
                r.underruns += 1;
                r.primed = false;
            }
        }
        out[written..].fill(0.0);
        r.count(now)
    }

    /// Where it stands, at `now`.
    pub fn count(&self, now: Instant) -> RingCount {
        self.lock().count(now)
    }

    /// Forget the sound held: a new channel, not a continuation.
    pub fn clear(&self) {
        let mut r = self.lock();
        r.frames.clear();
        r.primed = false;
        r.area = 0.0;
        r.window_from = None;
    }
}

impl Inner {
    /// Bring the fill's integral up to `now`, before the fill changes.
    fn integrate(&mut self, now: Instant) {
        if let Some(t) = self.touched {
            self.area += self.frames.len() as f64 * now.saturating_duration_since(t).as_secs_f64();
        }
        self.touched = Some(now);
    }

    fn taken(&self, now: Instant) -> bool {
        self.last_pull
            .is_some_and(|t| now.saturating_duration_since(t) <= TAKEN_WITHIN)
    }

    fn count(&self, now: Instant) -> RingCount {
        RingCount {
            fill: self.frames.len(),
            mean_fill: None,
            underruns: self.underruns,
            overruns: self.overruns,
            taken: self.taken(now),
            primed: self.primed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(n: usize, from: f32) -> Vec<f32> {
        (0..n).map(|i| from + i as f32).collect()
    }

    #[test]
    fn a_sink_hears_silence_until_the_target_is_held_then_the_sound_in_order() {
        let ring = SoundRing::new();
        let t = Instant::now();
        let mut out = vec![1.0; 200];
        ring.pull(&mut out, t);
        assert!(out.iter().all(|&s| s == 0.0));
        let target = ring.target_frames();
        let left = ramp(target, 0.0);
        let right = ramp(target, 0.5);
        ring.push(&left, &right, t);
        let count = ring.pull(&mut out, t);
        assert_eq!(&out[..4], &[0.0, 0.5, 1.0, 1.5]);
        assert_eq!(count.fill, target - 100);
        assert_eq!((count.underruns, count.overruns), (0, 0));
        assert!(count.taken);
    }

    #[test]
    fn an_empty_ring_is_one_counted_underrun_and_waits_for_the_target_again() {
        let ring = SoundRing::new();
        let t = Instant::now();
        let target = ring.target_frames();
        let mut out = vec![0.0; 2 * target];
        ring.pull(&mut out, t);
        ring.push(&ramp(target, 1.0), &ramp(target, 1.0), t);
        let mut more = vec![9.0; 2 * target + 20];
        let count = ring.pull(&mut more, t);
        assert_eq!(count.underruns, 1);
        assert!(more[2 * target..].iter().all(|&s| s == 0.0));
        // Short of the target, it plays silence and counts nothing more.
        ring.push(&ramp(10, 1.0), &ramp(10, 1.0), t);
        let count = ring.pull(&mut out, t);
        assert_eq!(count.underruns, 1);
        assert!(out.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn a_ring_past_its_capacity_drops_its_oldest_back_to_the_target_and_counts_it() {
        let ring = SoundRing::new();
        let t = Instant::now();
        let mut out = vec![0.0; 2];
        ring.pull(&mut out, t);
        let n = (CAPACITY_S * RATE_HZ) as usize + 1;
        let count = ring.push(&ramp(n, 0.0), &ramp(n, 0.0), t);
        assert_eq!(count.overruns, 1);
        assert_eq!(count.fill, ring.target_frames());
        // The newest sound is kept.
        ring.pull(&mut out, t);
        assert_eq!(out[0], (n - ring.target_frames()) as f32);
    }

    #[test]
    fn a_push_reports_the_fill_averaged_over_the_time_since_the_last() {
        let ring = SoundRing::new();
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        let mut out = vec![0.0; 2];
        ring.pull(&mut out, t);
        let first = ring.target_frames() + 1000;
        let count = ring.push(&vec![0.0; first], &vec![0.0; first], t);
        assert_eq!(count.mean_fill, None);
        // 1000 over the target for 10 ms, then 400 for 30 ms after a pull:
        // 550 over it on the mean, though the push itself finds 1400.
        let mut out = vec![0.0; 1200];
        ring.pull(&mut out, ms(10));
        let count = ring.push(&[0.0; 1000], &[0.0; 1000], ms(40));
        let over = |frames: f64| frames - ring.target_frames() as f64;
        assert_eq!(over(count.fill as f64), 1400.0);
        assert!(
            (over(count.mean_fill.unwrap()) - 550.0).abs() < 1e-6,
            "{count:?}"
        );
    }

    #[test]
    fn with_no_sink_the_ring_keeps_the_newest_target_and_counts_nothing() {
        let ring = SoundRing::new();
        let t = Instant::now();
        let n = 3 * (CAPACITY_S * RATE_HZ) as usize;
        let count = ring.push(&ramp(n, 0.0), &ramp(n, 0.0), t);
        assert_eq!(count.fill, ring.target_frames());
        assert_eq!((count.overruns, count.underruns), (0, 0));
        assert!(!count.taken);
        // A sink that stopped pulling stops counting too.
        let mut out = vec![0.0; 2];
        ring.pull(&mut out, t);
        let later = t + TAKEN_WITHIN + Duration::from_millis(1);
        let count = ring.push(&ramp(n, 0.0), &ramp(n, 0.0), later);
        assert_eq!(count.overruns, 0);
        assert!(!count.taken);
    }
}
