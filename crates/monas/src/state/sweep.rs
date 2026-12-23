// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! `SweepState` - the frequency-scanner mode (`lab_sweep`, `[9]`).
//!
//! A sweep maps a band wider than one sample-rate window by retuning the radio
//! across a series of positions, harvesting the FFT at each, and stitching the
//! results into one curve (frequency on the x-axis, dBFS on the y-axis). The
//! `sweep_task` drives the radio; this module holds the data model and the pure
//! math (position layout, curve projection) so it stays testable without hardware.

use std::sync::Arc;
use std::time::Instant;

/// Step = sample_rate × this, leaving a 10 % overlap at the window edges where
/// the FFT window function attenuates.
pub const SWEEP_OVERLAP_FACTOR: f64 = 0.9;
/// Samples discarded after a retune while the PLL settles (ms).
pub const SWEEP_SETTLING_MS: u64 = 25;
pub const DEFAULT_SWEEP_DWELL_MS: u64 = 200;

/// The decimals `marks` are written with in MHz on a scale `span_hz` wide: the
/// fewest that put each within half a hundredth of the scale of where it is,
/// so a mark never names a frequency its column is not at, and two marks never
/// read the same.
pub fn mhz_decimals(marks: &[u64], span_hz: u64) -> usize {
    (0..6)
        .find(|&n| {
            let unit = 10u64.pow(6 - n);
            marks.iter().all(|&hz| {
                let below = hz % unit;
                below.min(unit - below).saturating_mul(200) <= span_hz
            })
        })
        .unwrap_or(6) as usize
}

/// A stretch of the spectrum in words, `89.5\u{2013}90.5 MHz`.
pub fn mhz_range(start_hz: u64, stop_hz: u64) -> String {
    let n = mhz_decimals(&[start_hz, stop_hz], stop_hz.saturating_sub(start_hz));
    let mhz = |hz: u64| hz as f64 / 1e6;
    format!("{:.n$}\u{2013}{:.n$} MHz", mhz(start_hz), mhz(stop_hz))
}

#[derive(Clone, Debug, PartialEq)]
pub struct SweepConfig {
    pub start_hz: u64,
    pub stop_hz: u64,
    /// Explicit step in Hz, or 0 to derive it from the sample rate.
    pub step_hz: u64,
    pub dwell_ms: u64,
}

impl Default for SweepConfig {
    fn default() -> Self {
        Self {
            start_hz: 400_000_000,
            stop_hz: 500_000_000,
            step_hz: 0,
            dwell_ms: DEFAULT_SWEEP_DWELL_MS,
        }
    }
}

impl SweepConfig {
    /// Effective step: the configured value if set, otherwise sample_rate × overlap.
    pub fn effective_step_hz(&self, sample_rate: f64) -> u64 {
        if self.step_hz > 0 {
            self.step_hz
        } else {
            ((sample_rate * SWEEP_OVERLAP_FACTOR) as u64).max(1)
        }
    }

    /// Number of retune positions across `[start_hz, stop_hz]`.
    pub fn positions_total(&self, sample_rate: f64) -> usize {
        if self.stop_hz <= self.start_hz {
            return 0;
        }
        let span = self.stop_hz - self.start_hz;
        let step = self.effective_step_hz(sample_rate);
        (span / step) as usize + 1
    }

    /// Center frequency of position `i`.
    pub fn position_hz(&self, i: usize, sample_rate: f64) -> u64 {
        self.start_hz + self.effective_step_hz(sample_rate) * i as u64
    }

    /// The positions the radio tunes, each with its index, in order.
    ///
    /// A position outside the radio's reach, or in a gap between its bands,
    /// is left out rather than moved to the nearest edge: a reading taken at
    /// the edge and drawn at the position would be a reading of a frequency
    /// that was never tuned. A range saved on another radio (400-500 MHz on
    /// one that stops at 260) used to be swept as one edge, 145 times. The
    /// curve keeps the hole; a range with no position left is refused.
    pub fn tuned_positions(
        &self,
        sample_rate: f64,
        caps: &crate::hardware::DeviceCapabilities,
    ) -> Vec<(usize, u64)> {
        (0..self.positions_total(sample_rate))
            .map(|i| (i, self.position_hz(i, sample_rate)))
            .filter(|&(_, hz)| caps.tunes(hz))
            .collect()
    }
}

/// One completed sweep cycle: a stitched curve of bin center frequencies and the
/// peak / mean dBFS measured at each, ascending in frequency.
pub struct SweepFrame {
    pub start_hz: u64,
    pub stop_hz: u64,
    pub freq_hz: Vec<u64>,
    pub peak_dbfs: Vec<f32>,
    pub mean_dbfs: Vec<f32>,
    pub timestamp: Instant,
    pub cycle_count: u64,
    pub cycle_duration_ms: u64,
}

impl SweepFrame {
    pub fn point_spacing_hz(&self) -> Option<u64> {
        let first = *self.freq_hz.first()?;
        let last = *self.freq_hz.last()?;
        let intervals = self
            .freq_hz
            .len()
            .checked_sub(1)
            .filter(|count| *count > 0)? as u64;
        last.checked_sub(first).map(|span| span / intervals)
    }

    /// Project the stitched curve onto `width` horizontal buckets: each bucket
    /// holds the maximum dBFS of the bins that fall in it (peak or mean per
    /// `peak`). Empty buckets read `f32::NEG_INFINITY`.
    pub fn project(&self, width: usize, peak: bool) -> Vec<f32> {
        let mut out = vec![f32::NEG_INFINITY; width];
        if width == 0 || self.freq_hz.is_empty() || self.stop_hz <= self.start_hz {
            return out;
        }
        let span = (self.stop_hz - self.start_hz) as f64;
        let vals = if peak {
            &self.peak_dbfs
        } else {
            &self.mean_dbfs
        };
        for (i, &f) in self.freq_hz.iter().enumerate() {
            if f < self.start_hz || f >= self.stop_hz {
                continue;
            }
            let frac = (f - self.start_hz) as f64 / span;
            let bucket = ((frac * width as f64) as usize).min(width - 1);
            let v = vals.get(i).copied().unwrap_or(f32::NEG_INFINITY);
            if v > out[bucket] {
                out[bucket] = v;
            }
        }
        out
    }

    /// The `n` strongest distinct peaks as `(freq_hz, dbfs)` from the peak curve,
    /// keeping selected peaks at least `min_spacing_hz` apart so one broad signal
    /// doesn't fill the list. Strongest first. Powers the micro_sweep field view.
    pub fn top_peaks(&self, n: usize, min_spacing_hz: u64) -> Vec<(u64, f32)> {
        let len = self.freq_hz.len().min(self.peak_dbfs.len());
        let mut idx: Vec<usize> = (0..len)
            .filter(|&i| self.peak_dbfs[i].is_finite())
            .collect();
        idx.sort_by(|&a, &b| {
            self.peak_dbfs[b]
                .partial_cmp(&self.peak_dbfs[a])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut out: Vec<(u64, f32)> = Vec::new();
        for i in idx {
            let f = self.freq_hz[i];
            if out.iter().any(|(of, _)| f.abs_diff(*of) < min_spacing_hz) {
                continue;
            }
            out.push((f, self.peak_dbfs[i]));
            if out.len() >= n {
                break;
            }
        }
        out
    }

    /// Frequency at a horizontal fraction (0.0 = start, 1.0 = stop).
    pub fn freq_at_fraction(&self, frac: f64) -> u64 {
        let frac = frac.clamp(0.0, 1.0);
        self.start_hz + ((self.stop_hz - self.start_hz) as f64 * frac) as u64
    }
}

#[derive(Clone)]
pub struct SweepState {
    pub config: SweepConfig,
    /// True while the `lab_sweep` preset is active - drives the `sweep_task`.
    pub active: bool,
    /// Position the radio is currently parked on.
    pub current_hz: u64,
    /// Last completed sweep cycle, shared with the renderer.
    pub current_frame: Option<Arc<SweepFrame>>,
    pub positions_total: usize,
    pub positions_done: usize,
    pub cycle_count: u64,
    pub cycle_duration_ms: u64,
    pub generation: u64,
    /// Render the peak curve (`true`) or the mean curve (`false`); toggled by `[M]`.
    pub show_peak: bool,
    /// Cursor position as a 0..1 fraction across the band, set in the panel's
    /// focus mode (`None` = no cursor).
    pub cursor_frac: Option<f64>,
    /// Set by the `[Enter]` jump: the frequency to return to when sweep stops, so
    /// the radio lands on the cursor instead of the pre-sweep frequency.
    pub pending_tune: Option<u64>,
    /// The tuning the sweep interrupted, held for the whole run so it can be
    /// given back.
    ///
    /// `radio.frequency` follows the scanner from position to position, because
    /// the FFT worker stamps frames with it. So while a sweep runs, the field
    /// that normally means "where the user tuned" means "where the scan has got
    /// to" instead, and this is the only copy of the answer left. `Some` exactly
    /// while a sweep owns the tuner.
    pub pre_sweep_hz: Option<u64>,
}

/// What is left to do once a sweep gives the tuner back.
///
/// Not re-exported from `state`: it exists to be destructured at the two call
/// sites of `SweepState::end`, and neither of them has to name it.
pub struct SweepExit {
    /// Where the radio belongs now.
    pub tune_hz: u64,
    /// True when this was an `[Enter]` jump to the cursor rather than a plain
    /// stop, which is the difference between resuming RX and restoring whatever
    /// RX state the sweep interrupted.
    pub jumped: bool,
}

impl Default for SweepState {
    fn default() -> Self {
        Self {
            config: SweepConfig::default(),
            active: false,
            current_hz: 0,
            current_frame: None,
            positions_total: 0,
            positions_done: 0,
            cycle_count: 0,
            cycle_duration_ms: 0,
            generation: 0,
            show_peak: true,
            cursor_frac: None,
            pending_tune: None,
            pre_sweep_hz: None,
        }
    }
}

impl SweepState {
    /// Give the tuner back, and say where the radio belongs.
    ///
    /// Both ways out of a sweep come through here: the `sweep_task` noticing
    /// `active` went false, and `App` quitting while the scan is still running.
    /// The second one is why this returns the frequency rather than just
    /// restoring it - on quit there is no further loop iteration for the task to
    /// notice anything, the process simply ends, and `save_config` would write
    /// out whichever position the scan happened to be parked on as the user's
    /// tuned frequency. Quitting from `lab_sweep` would then reopen the app
    /// somewhere in the middle of the swept band.
    ///
    /// `tuned_hz` is `radio.frequency`, used only when no sweep was running, so
    /// this is safe to call unconditionally on a state that never swept.
    /// Calling it twice is safe too: the second call has nothing left to take
    /// and answers with whatever the caller wrote back after the first.
    pub fn end(&mut self, tuned_hz: u64) -> SweepExit {
        self.active = false;
        self.cursor_frac = None;
        let jump = self.pending_tune.take();
        let pre = self.pre_sweep_hz.take();
        SweepExit {
            tune_hz: jump.or(pre).unwrap_or(tuned_hz),
            jumped: jump.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As few decimals as the width needs, the same on every mark.
    #[test]
    fn a_range_is_written_as_finely_as_it_is_wide() {
        for (start, stop, said) in [
            (88_000_000, 108_000_000, "88\u{2013}108 MHz"),
            (89_500_000, 90_500_000, "89.5\u{2013}90.5 MHz"),
            (89_400_000, 90_500_000, "89.4\u{2013}90.5 MHz"),
            (90_050_000, 90_120_000, "90.05\u{2013}90.12 MHz"),
            (87_500_000, 108_000_000, "87.5\u{2013}108.0 MHz"),
            (90_000_001, 90_000_002, "90.000001\u{2013}90.000002 MHz"),
        ] {
            assert_eq!(mhz_range(start, stop), said);
        }
        // Nothing to be fine about, and no panic.
        assert_eq!(mhz_range(90_000_000, 90_000_000), "90\u{2013}90 MHz");
    }

    #[test]
    fn effective_step_uses_sample_rate_when_unset() {
        let c = SweepConfig {
            step_hz: 0,
            ..Default::default()
        };
        // 10 Msps × 0.9 = 9 MHz.
        assert_eq!(c.effective_step_hz(10_000_000.0), 9_000_000);
        // Explicit step wins.
        let c2 = SweepConfig {
            step_hz: 5_000_000,
            ..Default::default()
        };
        assert_eq!(c2.effective_step_hz(10_000_000.0), 5_000_000);
    }

    #[test]
    fn positions_total_matches_design_table() {
        // 400–500 MHz at 9 MHz step → 12 positions.
        let c = SweepConfig {
            start_hz: 400_000_000,
            stop_hz: 500_000_000,
            step_hz: 0,
            dwell_ms: 200,
        };
        assert_eq!(c.positions_total(10_000_000.0), 12);
        // 20 Msps → 18 MHz step → 6 positions.
        assert_eq!(c.positions_total(20_000_000.0), 6);
        // Degenerate range → no positions.
        let bad = SweepConfig {
            start_hz: 500_000_000,
            stop_hz: 400_000_000,
            ..Default::default()
        };
        assert_eq!(bad.positions_total(10_000_000.0), 0);
    }

    #[test]
    fn position_hz_steps_from_start() {
        let c = SweepConfig {
            start_hz: 400_000_000,
            stop_hz: 500_000_000,
            step_hz: 0,
            dwell_ms: 200,
        };
        assert_eq!(c.position_hz(0, 10_000_000.0), 400_000_000);
        assert_eq!(c.position_hz(2, 10_000_000.0), 418_000_000);
    }

    fn frame() -> SweepFrame {
        SweepFrame {
            start_hz: 400_000_000,
            stop_hz: 500_000_000,
            freq_hz: vec![400_000_000, 450_000_000, 499_000_000],
            peak_dbfs: vec![-80.0, -20.0, -60.0],
            mean_dbfs: vec![-90.0, -40.0, -70.0],
            timestamp: Instant::now(),
            cycle_count: 1,
            cycle_duration_ms: 2400,
        }
    }

    #[test]
    fn project_buckets_take_the_max() {
        let f = frame();
        let curve = f.project(10, true);
        assert_eq!(curve.len(), 10);
        // 400 MHz → bucket 0; 450 MHz → bucket 5; 499 MHz → bucket 9.
        assert_eq!(curve[0], -80.0);
        assert_eq!(curve[5], -20.0);
        assert_eq!(curve[9], -60.0);
        // An untouched bucket stays at -inf.
        assert_eq!(curve[3], f32::NEG_INFINITY);
        // Mean curve reads the other array.
        assert_eq!(f.project(10, false)[5], -40.0);
    }

    #[test]
    fn top_peaks_picks_strongest_and_spaces_them() {
        let f = SweepFrame {
            start_hz: 400_000_000,
            stop_hz: 500_000_000,
            freq_hz: vec![410_000_000, 410_500_000, 450_000_000, 480_000_000],
            peak_dbfs: vec![-30.0, -28.0, -50.0, -70.0],
            mean_dbfs: vec![-40.0, -38.0, -60.0, -80.0],
            timestamp: Instant::now(),
            cycle_count: 1,
            cycle_duration_ms: 2400,
        };
        // 1 MHz spacing collapses the two ~410 MHz bins into the stronger one.
        let peaks = f.top_peaks(3, 1_000_000);
        assert_eq!(peaks.len(), 3);
        assert_eq!(peaks[0].0, 410_500_000); // -28 is strongest
        assert!((peaks[0].1 - (-28.0)).abs() < 1e-6);
        assert_eq!(peaks[1].0, 450_000_000);
        assert_eq!(peaks[2].0, 480_000_000);
    }

    #[test]
    fn freq_at_fraction_spans_the_range() {
        let f = frame();
        assert_eq!(f.freq_at_fraction(0.0), 400_000_000);
        assert_eq!(f.freq_at_fraction(0.5), 450_000_000);
        assert_eq!(f.freq_at_fraction(1.0), 500_000_000);
        // Clamps out-of-range fractions.
        assert_eq!(f.freq_at_fraction(-1.0), 400_000_000);
    }

    #[test]
    fn point_spacing_uses_the_measured_trace() {
        let mut f = frame();
        f.freq_hz = vec![400_000_000, 400_333_333, 400_666_667, 401_000_000];
        assert_eq!(f.point_spacing_hz(), Some(333_333));
        f.freq_hz.truncate(1);
        assert_eq!(f.point_spacing_hz(), None);
    }

    /// A sweep in progress, parked on the position 12 MHz into the band, having
    /// interrupted a radio tuned to 145.5 MHz.
    fn mid_sweep() -> SweepState {
        SweepState {
            active: true,
            current_hz: 412_000_000,
            cursor_frac: Some(0.5),
            pre_sweep_hz: Some(145_500_000),
            ..SweepState::default()
        }
    }

    #[test]
    fn ending_a_sweep_gives_back_the_frequency_it_interrupted() {
        let mut sw = mid_sweep();
        // 412 MHz is where the scan is, not where anyone tuned.
        let exit = sw.end(412_000_000);
        assert_eq!(exit.tune_hz, 145_500_000);
        assert!(!exit.jumped);
        assert!(!sw.active);
        assert_eq!(sw.cursor_frac, None);
        assert_eq!(sw.pre_sweep_hz, None);
    }

    #[test]
    fn an_enter_jump_beats_the_pre_sweep_frequency() {
        let mut sw = mid_sweep();
        sw.pending_tune = Some(433_920_000);
        let exit = sw.end(412_000_000);
        assert_eq!(exit.tune_hz, 433_920_000);
        assert!(exit.jumped);
        assert_eq!(sw.pending_tune, None);
    }

    /// The cursor landing exactly on the pre-sweep frequency is still a jump.
    ///
    /// It used to be told apart by comparing the two frequencies, which made
    /// this case read as a plain stop and restored the RX state the sweep had
    /// interrupted instead of resuming. Asking whether a jump was requested
    /// answers the question that was actually being asked.
    #[test]
    fn a_jump_back_to_the_pre_sweep_frequency_is_still_a_jump() {
        let mut sw = mid_sweep();
        sw.pending_tune = Some(145_500_000);
        let exit = sw.end(412_000_000);
        assert_eq!(exit.tune_hz, 145_500_000);
        assert!(exit.jumped);
    }

    /// Quitting from a preset that never started a sweep must not retune.
    #[test]
    fn ending_without_a_sweep_keeps_the_tuned_frequency() {
        let mut sw = SweepState::default();
        let exit = sw.end(100_000_000);
        assert_eq!(exit.tune_hz, 100_000_000);
        assert!(!exit.jumped);
    }

    /// `App` on quit and the `sweep_task` can both reach the same state.
    ///
    /// Whichever gets there first takes the answer; the second must not then
    /// hand back a stale frequency, so it reads what the first wrote back.
    #[test]
    fn ending_twice_does_not_resurrect_the_scan_position() {
        let mut sw = mid_sweep();
        let first = sw.end(412_000_000);
        assert_eq!(first.tune_hz, 145_500_000);
        // The caller writes the answer back to radio.frequency, and passes it in.
        let second = sw.end(first.tune_hz);
        assert_eq!(second.tune_hz, 145_500_000);
        assert!(!second.jumped);
    }

    /// **A position the radio does not tune is left out**, never moved to
    /// the nearest edge: a range saved on another radio has none left on an
    /// HF+ and is refused; one across its 31-60 MHz gap keeps a hole; on a
    /// radio that tunes it all, every position stays.
    #[test]
    fn only_the_positions_the_radio_tunes_are_swept() {
        let hf = crate::hardware::native::airspyhf::observer_caps();
        let far = SweepConfig::default();
        assert!(
            far.tuned_positions(768e3, &hf).is_empty(),
            "400-500 MHz on a radio to 260"
        );
        let across = SweepConfig {
            start_hz: 25_000_000,
            stop_hz: 70_000_000,
            ..SweepConfig::default()
        };
        let tuned = across.tuned_positions(768e3, &hf);
        assert!(!tuned.is_empty());
        assert!(tuned.iter().all(|&(_, hz)| hf.tunes(hz)));
        assert!(
            tuned.len() < across.positions_total(768e3),
            "the gap left out"
        );
        assert!(tuned.iter().any(|&(_, hz)| hz < 31_000_000));
        assert!(tuned.iter().any(|&(_, hz)| hz >= 60_000_000));
        let hackrf = crate::hardware::native::hackrf::caps();
        assert_eq!(
            far.tuned_positions(10e6, &hackrf).len(),
            far.positions_total(10e6)
        );
    }
}
