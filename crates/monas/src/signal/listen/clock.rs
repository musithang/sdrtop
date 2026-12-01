// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The sink's clock: held to by the ring's fill, and measured.
//!
//! The radio's sample clock and the sound card's are never the same, and a
//! few tens of ppm apart is a ring that empties or overflows every minute.
//! The ring's fill says which way they differ: a sink that runs fast drains
//! it. So the rate converter's ratio is moved, by parts per million, to hold
//! the fill at its target.
//!
//! **Slow on purpose.** The fill jumps by a block each time the worker
//! pushes and each time the sink pulls, and the threads on either side wake
//! when the machine lets them. The follower smooths the fill over
//! [`SMOOTHING_S`] and answers over about ten seconds, so all that moves the
//! pitch by some tens of ppm, far below hearing, while a real clock
//! difference is still followed.
//!
//! **The difference is measured, not read off the loop.** The loop's own
//! state wanders with the same jitter, by more than it would be honest to
//! show. What the sink took is known exactly instead: every frame the worker
//! made, less what is still waiting. Over [`WINDOW_S`] of the radio's time
//! that against what the radio's clock says it should have taken is the
//! difference, with the standard error its own scatter gives. What the sink
//! had taken is averaged over each [`WINDOW_STEP_S`], frames made and fill
//! alike, never the smoothed fill, whose lag would bend the line while the
//! loop is still moving it. It is absent until a whole window has run,
//! and starts again after anything the count cannot see: an underrun (the
//! sink played silence no worker made) or an overrun (sound dropped
//! unplayed).

use std::collections::VecDeque;

use super::ring::RATE_HZ;

/// How long the fill is smoothed over, seconds.
pub const SMOOTHING_S: f64 = 2.0;
/// How much of the radio's time the measured difference spans, seconds.
pub const WINDOW_S: f64 = 60.0;
/// How often a point of the window is kept, and how long the fill is
/// averaged over for it, seconds.
pub const WINDOW_STEP_S: f64 = 1.0;
/// The loop's natural frequency, radians per second: ten seconds to answer,
/// critically damped.
const NATURAL_RAD_S: f64 = 0.1;
/// The most it adjusts, either way: a sound card further off than a
/// thousandth is broken, and following it would be audible.
const MAX_PPM: f64 = 1000.0;

/// One point of the window: over one step, the mean of the radio's time and
/// the mean of what the sink had taken by then, frames.
#[derive(Clone, Copy, Debug)]
struct Point {
    t_s: f64,
    taken: f64,
}

/// A step in progress: the integrals over it of the time and of what the
/// sink had taken, and its length.
#[derive(Clone, Copy, Debug, Default)]
struct Step {
    t: f64,
    taken: f64,
    span: f64,
}

/// How much faster a sink's clock runs than the radio's, with its standard
/// error, ppm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockReading {
    pub ppm: f64,
    pub sigma_ppm: f64,
}

/// The loop that holds the ring's fill at its target, and the measurement
/// of the sink's clock beside it.
#[derive(Clone, Debug)]
pub struct ClockFollower {
    target_s: f64,
    smoothed_s: Option<f64>,
    integral_ppm: f64,
    ppm: f64,
    /// The radio's time and the frames made since the follower started.
    t_s: f64,
    made: f64,
    /// The step in progress; None before the first update, whose mean
    /// still holds the ring's filling.
    step: Option<Step>,
    window: VecDeque<Point>,
}

impl ClockFollower {
    /// A follower holding the ring at `target_s` seconds of sound.
    pub fn new(target_s: f64) -> Self {
        Self {
            target_s,
            smoothed_s: None,
            integral_ppm: 0.0,
            ppm: 0.0,
            t_s: 0.0,
            made: 0.0,
            step: None,
            window: VecDeque::new(),
        }
    }

    /// The worker made `made` frames from `dt_s` of the radio's time, and
    /// the fill has averaged `fill_s` seconds since the last update: the
    /// adjustment to make now, ppm.
    ///
    /// The loop: the fill's error `e` moves as `de/dt = (sink - ppm)·1e-6`,
    /// and `ppm = kp·e + ki·∫e` with `kp = 2ζω/1e-6`, `ki = ω²/1e-6` and
    /// `ζ = 1` gives it two equal poles at `-ω`.
    pub fn update(&mut self, fill_s: f64, made: usize, dt_s: f64) -> f64 {
        if !(fill_s.is_finite() && dt_s.is_finite() && dt_s > 0.0) {
            return self.ppm;
        }
        // The ring has just filled to its target when a sink starts: that
        // is where the smoothing starts, not at a mean that still holds the
        // filling.
        let smoothed = match self.smoothed_s {
            Some(s) => s + (1.0 - (-dt_s / SMOOTHING_S).exp()) * (fill_s - s),
            None => self.target_s,
        };
        self.smoothed_s = Some(smoothed);
        let error = self.target_s - smoothed;
        let kp = 2.0 * NATURAL_RAD_S / 1e-6;
        let ki = NATURAL_RAD_S * NATURAL_RAD_S / 1e-6;
        self.integral_ppm = (self.integral_ppm + ki * error * dt_s).clamp(-MAX_PPM, MAX_PPM);
        self.ppm = (kp * error + self.integral_ppm).clamp(-MAX_PPM, MAX_PPM);

        // Over the interval this update closes, the frames made stood at
        // what the last push left (this block's arrive at its end), and the
        // fill had the mean the ring measured: what the sink had taken,
        // averaged alike, so the two never drift apart in time.
        if let Some(step) = &mut self.step {
            step.t += (self.t_s + dt_s / 2.0) * dt_s;
            step.taken += (self.made - fill_s * RATE_HZ) * dt_s;
            step.span += dt_s;
            if step.span >= WINDOW_STEP_S {
                self.window.push_back(Point {
                    t_s: step.t / step.span,
                    taken: step.taken / step.span,
                });
                *step = Step::default();
            }
        } else {
            self.step = Some(Step::default());
        }
        self.t_s += dt_s;
        self.made += made as f64;
        // Keep the newest point a whole window older than the last.
        if let Some(last) = self.window.back().map(|p| p.t_s) {
            while self.window.len() > 2 && last - self.window[1].t_s >= WINDOW_S {
                self.window.pop_front();
            }
        }
        self.ppm
    }

    /// The adjustment in force, ppm.
    pub fn ppm(&self) -> f64 {
        self.ppm
    }

    /// How much faster the sink's clock runs than the radio's, over the
    /// last [`WINDOW_S`] of the radio's time; None until a whole window has
    /// run.
    ///
    /// What the sink had taken by each point is the frames made less the
    /// fill; the line through all of them, by least squares, has the sink's
    /// rate for its slope, and the scatter about it gives the slope's
    /// standard error.
    pub fn clock(&self) -> Option<ClockReading> {
        let (first, last) = (self.window.front()?, self.window.back()?);
        if last.t_s - first.t_s < WINDOW_S {
            return None;
        }
        let n = self.window.len() as f64;
        let taken = |p: &Point| p.taken;
        let mean_t = self.window.iter().map(|p| p.t_s).sum::<f64>() / n;
        let mean_y = self.window.iter().map(taken).sum::<f64>() / n;
        let (mut stt, mut sty) = (0.0, 0.0);
        for p in &self.window {
            stt += (p.t_s - mean_t).powi(2);
            sty += (p.t_s - mean_t) * (taken(p) - mean_y);
        }
        let slope = sty / stt;
        let residuals: Vec<f64> = self
            .window
            .iter()
            .map(|p| taken(p) - mean_y - slope * (p.t_s - mean_t))
            .collect();
        let scatter: f64 = residuals.iter().map(|r| r * r).sum();
        // Neighbouring points share the fill's slow wander, so they are
        // fewer independent points than they look: the error is widened by
        // what their correlation says (the usual AR(1) correction).
        let lag1: f64 = residuals.windows(2).map(|w| w[0] * w[1]).sum();
        let rho = if scatter > 0.0 {
            (lag1 / scatter).clamp(0.0, 0.9)
        } else {
            0.0
        };
        let widen = ((1.0 + rho) / (1.0 - rho)).sqrt();
        let slope_sigma = widen * (scatter / (n - 2.0) / stt).sqrt();
        Some(ClockReading {
            ppm: (slope / RATE_HZ - 1.0) * 1e6,
            sigma_ppm: slope_sigma / RATE_HZ * 1e6,
        })
    }

    /// Start the measurement again, keeping the loop: the sink played
    /// something the count cannot see.
    pub fn restart_window(&mut self) {
        self.window.clear();
        self.step = None;
    }

    /// Start again: a new sink, or none.
    pub fn reset(&mut self) {
        *self = Self::new(self.target_s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::listen::ring::{RingCount, SoundRing, TARGET_S};
    use std::time::{Duration, Instant};

    /// Over the last minute: the mean fill's distance from the target, and
    /// the most the adjustment strayed from the sink's clock; over the whole
    /// run, every difference shown, and when the first was.
    struct Followed {
        shown: Vec<ClockReading>,
        first_shown_s: Option<f64>,
        fill_off_s: f64,
        worst_adjust_ppm: f64,
        count: RingCount,
    }

    /// A worker pushing a block of `block_ms` of the radio's time,
    /// converted at the follower's ratio, and a sink pulling 1024 frames
    /// whenever its own clock, `sink_ppm` off the radio's, has played them,
    /// on a millisecond grid. With `jitter`, each of them wakes up to 3 ms
    /// late, as threads do.
    fn run(sink_ppm: f64, block_ms: u64, jitter: bool, seconds: f64) -> Followed {
        let ring = SoundRing::new();
        let mut clock = ClockFollower::new(TARGET_S);
        let start = Instant::now();
        let chunk = 1024usize;
        let block_s = block_ms as f64 / 1e3;
        let (mut owed, mut played) = (0.0f64, 0.0f64);
        let mut out = vec![0.0f32; 2 * chunk];
        let (mut fills, mut n, mut worst) = (0.0, 0, 0.0f64);
        let (mut shown, mut first_shown_s) = (Vec::new(), None);
        let mut seed = 12_345u32;
        let mut late = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if jitter {
                u64::from(seed >> 30)
            } else {
                0
            }
        };
        let (mut push_due, mut pull_due) = (block_ms + late(), 0u64);
        let mut seen = (0, 0);
        for ms in 1..(seconds * 1e3) as u64 {
            let now = start + Duration::from_millis(ms);
            if ms >= push_due {
                push_due = (ms / block_ms + 1) * block_ms + late();
                owed += block_s * RATE_HZ * (1.0 + clock.ppm() * 1e-6);
                let frames = owed.floor() as usize;
                owed -= frames as f64;
                let count = ring.push(&vec![0.1; frames], &vec![0.1; frames], now);
                if (count.underruns, count.overruns) != seen {
                    seen = (count.underruns, count.overruns);
                    clock.restart_window();
                }
                if count.primed {
                    let mean = count.mean_fill.unwrap_or(count.fill as f64);
                    clock.update(mean / RATE_HZ, frames, block_s);
                }
                if let Some(reading) = clock.clock() {
                    shown.push(reading);
                    first_shown_s.get_or_insert(ms as f64 / 1e3);
                }
                if ms as f64 > (seconds - 60.0) * 1e3 {
                    fills += count.mean_fill.unwrap_or(0.0) / RATE_HZ;
                    n += 1;
                    worst = worst.max((clock.ppm() - sink_ppm).abs());
                }
            }
            played += 1e-3 * RATE_HZ * (1.0 + sink_ppm * 1e-6);
            if played >= chunk as f64 && pull_due == 0 {
                pull_due = ms + late();
            }
            if pull_due != 0 && ms >= pull_due {
                while played >= chunk as f64 {
                    played -= chunk as f64;
                    ring.pull(&mut out, now);
                }
                pull_due = 0;
            }
        }
        Followed {
            shown,
            first_shown_s,
            fill_off_s: (fills / n as f64 - TARGET_S).abs(),
            worst_adjust_ppm: worst,
            count: ring.count(start + Duration::from_secs_f64(seconds)),
        }
    }

    fn assert_followed(f: &Followed, sink_ppm: f64) {
        let wrong: Vec<_> = f
            .shown
            .iter()
            .filter(|r| (r.ppm - sink_ppm).abs() >= 3.0 * r.sigma_ppm)
            .collect();
        assert!(
            wrong.is_empty(),
            "showed {:?} of {sink_ppm}",
            &wrong[..wrong.len().min(5)]
        );
        let first = f.first_shown_s.expect("never shown");
        assert!(
            (WINDOW_S..WINDOW_S + 5.0).contains(&first),
            "first shown at {first} s"
        );
        assert!(f.fill_off_s < 0.002, "the fill sat {} s off", f.fill_off_s);
        // A quarter of a cent: the pitch moves, nobody hears it.
        assert!(
            f.worst_adjust_ppm < 150.0,
            "adjusted {} ppm off",
            f.worst_adjust_ppm
        );
        // One underrun at most: the first pull of all, before the ring primed.
        assert!(f.count.underruns <= 1, "{:?}", f.count);
        assert_eq!(f.count.overruns, 0);
    }

    #[test]
    fn a_fast_sink_is_followed_and_measured() {
        assert_followed(&run(73.0, 20, false, 200.0), 73.0);
    }

    #[test]
    fn a_slow_sink_is_followed_and_measured() {
        assert_followed(&run(-120.0, 20, false, 200.0), -120.0);
    }

    #[test]
    fn equal_clocks_are_measured_as_equal() {
        assert_followed(&run(0.0, 20, false, 200.0), 0.0);
    }

    /// Long blocks, and threads that wake late: the pitch moves more, the
    /// measurement does not.
    #[test]
    fn late_threads_and_long_blocks_do_not_move_the_measurement() {
        for sink_ppm in [0.0, 73.0, -300.0] {
            assert_followed(&run(sink_ppm, 85, true, 200.0), sink_ppm);
        }
    }

    #[test]
    fn a_restarted_window_shows_nothing_until_it_is_whole_again() {
        let mut clock = ClockFollower::new(TARGET_S);
        for _ in 0..(63.0 / 0.02) as usize {
            clock.update(TARGET_S, 960, 0.02);
        }
        assert!(
            clock.clock().is_some_and(|r| r.ppm.abs() < 1e-3),
            "{:?}",
            clock.clock()
        );
        clock.restart_window();
        assert_eq!(clock.clock(), None);
        for _ in 0..(60.0 / 0.02) as usize {
            clock.update(TARGET_S, 960, 0.02);
        }
        assert_eq!(clock.clock(), None);
    }
}
