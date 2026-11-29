# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

import math
import random
import unittest

from optical import measure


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


if __name__ == "__main__":
    unittest.main()
