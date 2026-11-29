# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

import math
import random
import unittest

from match import assess, parse_bound, reference_at, reference_readings, trace_noise


class MatchTest(unittest.TestCase):
    def setUp(self):
        noise = random.Random(100)
        self.reference = [(t, 50 + noise.uniform(-0.05, 0.05)) for t in range(1, 781)]
        start = 235
        readings = reference_readings(self.reference)
        self.trace = [
            (t + 0.25, reference_at(start + t + 0.25, readings) + 0.006) for t in range(5, 195, 2)
        ]
        self.start = start

    def test_fractional_readings_and_constant_frequency_bias_recover_the_start(self):
        result = assess(self.trace, self.reference, 1, 600, "relative")
        self.assertEqual(result["status"], "candidate")
        self.assertEqual(result["estimate"]["start_elapsed_s"], self.start)
        self.assertNotIn("start_utc", result["estimate"])
        self.assertAlmostEqual(result["estimate"]["centered_rms_hz"], 0.0)

    def fractional_trace(self, start):
        readings = reference_readings(self.reference)
        return [(t + 0.25, reference_at(start + t + 0.25, readings) - 0.004) for t in range(5, 195, 2)]

    def test_the_reference_model_smooths_alike_at_every_phase(self):
        # A reading between two reference seconds must see the same smoothing
        # as one on a second, or the match shifts with the reading's phase.
        impulse = reference_readings([(t, 1.0 if t == 0 else 0.0) for t in range(-8, 9)])
        widths = []
        for phase in (0.0, 0.25, 0.4375, 0.5, 0.75):
            weights = [(phase + k, reference_at(phase + k, impulse)) for k in range(-4, 5)]
            total = sum(w for _, w in weights)
            centre = sum(d * w for d, w in weights) / total
            widths.append(sum(w * (d - centre) ** 2 for d, w in weights) / total)
        self.assertLess(max(widths) / min(widths), 1.15, widths)

    def test_a_start_between_whole_seconds_is_recovered(self):
        result = assess(self.fractional_trace(235.4), self.reference, 1, 600, "relative")
        self.assertEqual(result["status"], "candidate")
        self.assertAlmostEqual(result["estimate"]["start_elapsed_s"], 235.4, delta=0.01)
        self.assertAlmostEqual(result["estimate"]["centered_rms_hz"], 0.0, delta=1e-5)

    def test_a_utc_estimate_keeps_its_fraction_of_a_second(self):
        result = assess(self.fractional_trace(235.4), self.reference, 1, 600, "utc")
        self.assertEqual(result["estimate"]["start_utc"], "1970-01-01T00:03:55.400Z")

    def test_repeated_reference_pattern_remains_ambiguous(self):
        shift = 950
        ref = self.reference + [(t + shift, hz) for t, hz in self.reference]
        result = assess(self.trace, ref, 1, 1500, "relative")
        self.assertEqual(result["reason"], "ambiguous_match")
        self.assertIsNone(result["estimate"])
        self.assertEqual(
            {peak["start_elapsed_s"] for peak in result["candidates"][:2]},
            {self.start, self.start + shift},
        )

    def test_two_distinct_peaks_ten_seconds_apart_remain_ambiguous(self):
        shape = [0, .008, .016, .012, .006, .001, -.008, -.014, -.012, -.007]
        reference = [(t, 50 + shape[t % len(shape)]) for t in range(500)]
        grid = reference_readings(reference)
        trace = [(t + 0.25, reference_at(235.4 + t + 0.25, grid)) for t in range(5, 195, 2)]

        result = assess(trace, reference, 233, 248, "relative")

        self.assertEqual(result["reason"], "ambiguous_match")
        self.assertIsNone(result["estimate"])
        self.assertEqual(
            {peak["start_elapsed_s"] for peak in result["candidates"][:2]},
            {235.4, 245.4},
        )

    def test_identical_shapes_from_different_nominal_grids_are_refused(self):
        other_grid = [(t, hz + 10) for t, hz in self.reference]
        result = assess(self.trace, other_grid, 1, 600, "relative")
        self.assertEqual(result["reason"], "nominal_grid_mismatch")
        self.assertIsNone(result["estimate"])
        self.assertEqual(result["candidates"], [])

    def test_a_sixty_hertz_trace_can_match_its_own_grid(self):
        trace = [(t, hz + 10) for t, hz in self.trace]
        reference = [(t, hz + 10) for t, hz in self.reference]
        result = assess(trace, reference, 1, 600, "relative")
        self.assertEqual(result["status"], "candidate")
        self.assertEqual(result["estimate"]["start_elapsed_s"], self.start)

    def test_short_or_rescaled_perfect_correlation_is_only_a_candidate(self):
        short = assess(self.trace[:55], self.reference, 1, 600, "relative")
        self.assertEqual(short["reason"], "insufficient_duration")
        self.assertEqual(short["candidates"][0]["start_elapsed_s"], self.start)
        self.assertIsNone(short["estimate"])

        rescaled = [(t, 50 + 2 * (hz - 50)) for t, hz in self.trace]
        result = assess(rescaled, self.reference, 1, 600, "relative")
        self.assertEqual(result["reason"], "gain_mismatch")
        self.assertEqual(result["candidates"][0]["start_elapsed_s"], self.start)
        self.assertAlmostEqual(result["candidates"][0]["gain"], 2.0, places=3)
        self.assertIsNone(result["estimate"])

    def test_a_residual_within_the_trace_noise_is_a_candidate(self):
        noise = random.Random(7)
        noisy = [(t, hz + noise.gauss(0, 0.003)) for t, hz in self.trace]
        result = assess(noisy, self.reference, 1, 600, "relative")
        self.assertGreater(result["estimate"]["centered_rms_hz"], 0.0025)
        self.assertEqual(result["status"], "candidate")
        self.assertAlmostEqual(result["estimate"]["start_elapsed_s"], self.start, delta=0.5)

    def test_a_residual_far_above_the_trace_noise_remains_indeterminate(self):
        noise = random.Random(8)
        # A mean-reverting walk: grid-like drift without a repeating pattern.
        smooth, deviation = {}, 0.0
        for t in range(1, 781):
            deviation = 0.995 * deviation + noise.gauss(0, 0.002)
            smooth[t] = 50 + deviation

        def grid_hz(time):
            whole = math.floor(time)
            return smooth[whole] + (time - whole) * (smooth[whole + 1] - smooth[whole])

        reference = sorted(smooth.items())
        # A slow square wave the reference does not contain, on a smooth trace.
        trace = [
            (t + 0.25, grid_hz(235 + t + 0.25) + (0.004 if t % 20 < 10 else -0.004) + noise.gauss(0, 0.0002))
            for t in range(5, 195, 2)
        ]
        result = assess(trace, reference, 1, 600, "relative")
        self.assertGreater(result["candidates"][0]["centered_rms_hz"], 1.5 * result["trace_noise_hz"])
        self.assertEqual(result["reason"], "large_residual")
        self.assertIsNone(result["estimate"])

    def test_a_clean_match_has_a_small_start_uncertainty(self):
        result = assess(self.fractional_trace(235.4), self.reference, 1, 600, "relative")
        self.assertLess(result["estimate"]["start_sigma_s"], 0.02)

    def test_a_noisy_match_has_a_wider_uncertainty_that_covers_the_start(self):
        sigmas = []
        for noise_hz in (0.003, 0.006):
            noise = random.Random(17)
            noisy = [(t, hz + noise.gauss(0, noise_hz)) for t, hz in self.fractional_trace(235.4)]
            estimate = assess(noisy, self.reference, 1, 600, "relative")["estimate"]
            self.assertLess(abs(estimate["start_elapsed_s"] - 235.4), 3 * estimate["start_sigma_s"])
            sigmas.append(estimate["start_sigma_s"])
        self.assertGreater(sigmas[0], 0.0)
        self.assertGreater(sigmas[1], 1.5 * sigmas[0])

    def test_trace_noise_is_measured_on_an_uneven_hop(self):
        noise = random.Random(9)
        times, time = [], 3.0
        while time < 400:
            times.append(time)
            time += 1.888 if len(times) % 2 else 2.112
        trace = [(t, 50 + 0.0001 * t + noise.gauss(0, 0.005)) for t in times]
        self.assertAlmostEqual(trace_noise(trace), 0.005, delta=0.0008)
        self.assertIsNone(trace_noise(trace[:5]))

    def test_excluded_start_and_truncated_peak_remain_indeterminate(self):
        wrong = assess(self.trace, self.reference, 455, 600, "relative")
        edge = assess(self.trace, self.reference, self.start, 600, "relative")
        self.assertEqual(wrong["reason"], "weak_match")
        self.assertEqual(edge["reason"], "match_at_search_edge")
        self.assertIsNone(wrong["estimate"])
        self.assertIsNone(edge["estimate"])

    def test_sparse_and_steady_traces_remain_indeterminate(self):
        sparse = [(t, hz if index < 8 else None) for index, (t, hz) in enumerate(self.trace)]
        steady = [(t, 50.0) for t, _ in self.trace]
        self.assertEqual(assess(sparse, self.reference, 1, 600, "relative")["reason"], "insufficient_trace")
        result = assess(steady, self.reference, 1, 600, "relative")
        self.assertEqual(result["reason"], "insufficient_variation")
        self.assertIsNone(result["estimate"])

    def test_reference_gaps_and_empty_search_window_supply_no_evidence(self):
        gapped = [(t, hz) for t, hz in self.reference if not 200 <= t <= 430]
        readings = reference_readings(gapped)
        self.assertIsNotNone(reference_at(198.0, readings))
        self.assertIsNone(reference_at(198.5, readings))
        self.assertIsNone(reference_at(431.5, readings))
        self.assertIsNotNone(reference_at(432.0, readings))
        result = assess(self.trace, gapped, 230, 240, "relative")
        self.assertEqual(result["reason"], "no_comparable_reference")
        result = assess(self.trace, gapped, 240, 230, "relative")
        self.assertEqual(result["reason"], "no_reference_coverage")

    def test_utc_search_bounds_require_an_explicit_timezone(self):
        self.assertEqual(parse_bound("1970-01-01T01:02:03+01:00", "utc"), 123)
        self.assertEqual(parse_bound("123", "relative"), 123)
        with self.assertRaises(ValueError):
            parse_bound("1970-01-01T00:02:03", "utc")
        with self.assertRaises(ValueError):
            parse_bound("1970-01-01T00:02:03Z", "relative")


if __name__ == "__main__":
    unittest.main()
