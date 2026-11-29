# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

import math
import random
import unittest

from match import assess, parse_bound, smooth_reference


class MatchTest(unittest.TestCase):
    def setUp(self):
        noise = random.Random(100)
        self.reference = [(t, 50 + noise.uniform(-0.05, 0.05)) for t in range(1, 781)]
        start = 235
        raw = dict(self.reference)

        def at(second):
            return (raw[second - 1] + 2 * raw[second] + raw[second + 1]) / 4

        self.trace = [
            (t + 0.25, 0.75 * at(start + t) + 0.25 * at(start + t + 1) + 0.006)
            for t in range(5, 195, 2)
        ]
        self.start = start

    def test_fractional_readings_and_constant_frequency_bias_recover_the_start(self):
        result = assess(self.trace, self.reference, 1, 600, "relative")
        self.assertEqual(result["status"], "candidate")
        self.assertEqual(result["estimate"]["start_elapsed_s"], self.start)
        self.assertNotIn("start_utc", result["estimate"])
        self.assertAlmostEqual(result["estimate"]["centered_rms_hz"], 0.0)

    def fractional_trace(self, start):
        grid = smooth_reference(self.reference)

        def at(time):
            whole = math.floor(time)
            return grid[whole] + (time - whole) * (grid[whole + 1] - grid[whole])

        return [(t + 0.25, at(start + t + 0.25) - 0.004) for t in range(5, 195, 2)]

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

    def test_short_or_rescaled_perfect_correlation_is_only_a_candidate(self):
        short = assess(self.trace[:55], self.reference, 1, 600, "relative")
        self.assertEqual(short["reason"], "insufficient_duration")
        self.assertEqual(short["candidates"][0]["start_elapsed_s"], self.start)
        self.assertIsNone(short["estimate"])

        rescaled = [(t, 50 + 2 * (hz - 50)) for t, hz in self.trace]
        result = assess(rescaled, self.reference, 1, 600, "relative")
        self.assertEqual(result["reason"], "large_residual")
        self.assertEqual(result["candidates"][0]["start_elapsed_s"], self.start)
        self.assertIsNone(result["estimate"])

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
        grid = smooth_reference(gapped)
        self.assertIn(198, grid)
        self.assertNotIn(199, grid)
        self.assertNotIn(431, grid)
        self.assertIn(432, grid)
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
