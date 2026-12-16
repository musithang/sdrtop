# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

import math
import random
import unittest

from optical import choose_readout, measure, regular_clock


class OpticalTest(unittest.TestCase):
    def scene(self, flicker=True, frequency=100.24, exposure=0.002):
        height = 32
        readout = 0.020
        noise = random.Random(989)
        timestamps = [i / 30 + 0.001 * math.sin(i / 7) for i in range(421)]
        x = math.pi * frequency * exposure
        amplitude = 20 * math.sin(x) / x if flicker else 0
        frames = []
        for timestamp in timestamps:
            frame_offset = 130 + 5 * math.sin(timestamp / 3)
            frame = []
            for row in range(height):
                sample = timestamp + readout * row / (height - 1) + exposure / 2
                light = amplitude * math.cos(math.tau * frequency * sample)
                frame.append(round(frame_offset + row / 4 + light + noise.uniform(-0.3, 0.3)))
            frames.append(frame)
        return timestamps, frames, height, readout, exposure, 50

    def test_flicker_is_recovered_using_actual_frame_times(self):
        trace = list(measure(*self.scene()))
        self.assertGreaterEqual(len(trace), 5)
        for time, hz, reason in trace:
            self.assertEqual(reason, "")
            self.assertEqual(time % 2, 0)
            self.assertAlmostEqual(hz, 50.12, delta=0.002)

    def test_daylight_and_one_full_cycle_of_exposure_give_no_reading(self):
        for fixture in (self.scene(flicker=False), self.scene(frequency=100, exposure=0.010)):
            trace = list(measure(*fixture))
            self.assertTrue(trace)
            self.assertTrue(all(hz is None and why == "insufficient_flicker_contrast"
                                for _, hz, why in trace))

    def test_gap_is_kept_and_impossible_readout_is_refused(self):
        timestamps, frames, height, readout, exposure, nominal = self.scene()
        keep = [index for index, time in enumerate(timestamps) if not 5 < time < 5.2]
        trace = list(measure([timestamps[index] for index in keep], [frames[index] for index in keep],
                             height, readout, exposure, nominal))
        self.assertIn((4, None, "gap_in_usable_frames"), trace)
        self.assertTrue(any(hz is not None for time, hz, _ in trace if time >= 8))
        with self.assertRaisesRegex(ValueError, "shortest frame interval"):
            list(measure(timestamps, frames, height, 0.040, exposure, nominal))

    def test_rounded_timestamps_are_replaced_by_the_regular_frame_clock(self):
        period = 0.03333117
        frames = [k for k in range(3705) if k not in (900, 901, 2000)]
        actual = [0.0123 + k * period for k in frames]
        quantum = 1 / 600
        stamps = [round(t / quantum) * quantum for t in actual]
        origin = stamps[0]
        clock = regular_clock([t - origin for t in stamps], quantum)
        self.assertEqual(len(clock), len(frames))
        # The fit is a line, so its error against the true clock is a fixed
        # phase and a part-per-million rate, not the rounding's sawtooth.
        fitted_period = (clock[-1] - clock[0]) / (frames[-1] - frames[0])
        self.assertAlmostEqual(fitted_period / period, 1, delta=5e-6)
        for fitted, true in zip(clock, actual):
            self.assertAlmostEqual(fitted, true - origin, delta=2e-4)

    def test_frame_times_that_really_vary_are_not_regularised(self):
        timestamps = self.scene()[0]
        with self.assertRaisesRegex(ValueError, "regular"):
            regular_clock(timestamps, 1 / 90000)

    def test_the_readout_that_best_explains_the_row_pattern_is_chosen(self):
        timestamps, frames, height, readout, exposure, nominal = self.scene()
        chosen, explained = choose_readout(frames, height, 2 * nominal, 0.010, 0.030)
        self.assertAlmostEqual(chosen, readout, delta=0.0005)
        self.assertGreater(explained, 0.5)

    def test_a_best_readout_at_the_edge_of_the_search_is_refused(self):
        timestamps, frames, height, readout, exposure, nominal = self.scene()
        with self.assertRaisesRegex(ValueError, "edge"):
            choose_readout(frames, height, 2 * nominal, 0.010, 0.016)

    def test_rows_without_flicker_give_no_readout(self):
        timestamps, frames, height, readout, exposure, nominal = self.scene(flicker=False)
        with self.assertRaisesRegex(ValueError, "flicker"):
            choose_readout(frames, height, 2 * nominal, 0.010, 0.030)


if __name__ == "__main__":
    unittest.main()
