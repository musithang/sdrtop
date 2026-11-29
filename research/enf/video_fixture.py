# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

"""Render synthetic rolling-shutter video from the Freiburg audio fixture."""

import argparse
import csv
import json
import math
from pathlib import Path
import random
import subprocess


FPS = 30
WIDTH = 32
HEIGHT = 48
READOUT_S = 0.020


def render_rows(reference, duration_s, exposure_s, flicker):
    phase_cycles = [0.0]
    for a, b in zip(reference, reference[1:]):
        # Over each second the frequency is linear. Integrate the second harmonic.
        phase_cycles.append(phase_cycles[-1] + a + b)
    noise = random.Random(0x564944)
    for frame in range(duration_s * FPS):
        when = frame / FPS
        level = 125 + 10 * math.sin(2 * math.pi * when / 37)
        pixels = bytearray()
        for row in range(HEIGHT):
            midpoint = when + READOUT_S * row / (HEIGHT - 1) + exposure_s / 2
            second = int(midpoint)
            frac = midpoint - second
            start_hz, end_hz = reference[second:second + 2]
            delta_hz = end_hz - start_hz
            cycles = phase_cycles[second] + 2 * start_hz * frac + delta_hz * frac**2
            optical_hz = 2 * (start_hz + delta_hz * frac)
            integration = math.pi * optical_hz * exposure_s
            amplitude = 22 * math.sin(integration) / integration if flicker else 0
            brightness = level + 0.22 * row + amplitude * math.cos(math.tau * cycles)
            pixels.extend(bytes([round(brightness + noise.uniform(-0.5, 0.5))]) * WIDTH)
        yield pixels


def write_clip(output, frames, audio=None):
    command = [
        "ffmpeg", "-v", "error", "-n", "-f", "rawvideo", "-pixel_format", "gray",
        "-video_size", f"{WIDTH}x{HEIGHT}", "-framerate", str(FPS), "-i", "pipe:0",
    ]
    if audio is not None:
        command += ["-i", audio, "-c:a", "pcm_s16le"]
    command += ["-c:v", "ffv1", "-threads", "1", output]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as process:
        try:
            for frame in frames:
                process.stdin.write(frame)
        finally:
            process.stdin.close()
        if process.wait():
            raise ValueError(f"FFmpeg failed to render {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path, help="directory from fixtures.py")
    parser.add_argument("output", type=Path, help="new directory for the videos")
    args = parser.parse_args()
    try:
        truth = json.loads((args.fixture / "ground-truth.json").read_text(encoding="utf-8"))
        start = truth["start_unix_s"]
        duration = truth["duration_s"]
        with (args.fixture / "reference.csv").open(encoding="utf-8", newline="") as stream:
            grid = {int(row["unix_s"]): float(row["frequency_hz"]) for row in csv.DictReader(stream)}
        reference = [grid[s] for s in range(start, start + duration + 1)]
        args.output.mkdir()
        for name, exposure_ms, flicker in (
            ("stationary", 2, True),
            ("daylight", 2, False),
            ("long-exposure", 10, True),
        ):
            audio = args.fixture / "drifting.wav" if name == "stationary" else None
            frames = render_rows(reference, duration, exposure_ms / 1000, flicker)
            write_clip(args.output / f"{name}.nut", frames, audio)
    except (KeyError, OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
