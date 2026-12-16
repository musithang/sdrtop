# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

"""Prepare audio test fixtures from a downloaded Energy-Charts frequency series."""

import argparse
import csv
from datetime import datetime, timezone
import json
import math
from pathlib import Path
import random
import struct
import wave


RATE_HZ = 8000
DURATION_S = 300
HARMONIC = 2
SEED = 0x454E46


def read_reference(path):
    with path.open(encoding="utf-8") as source:
        data = json.load(source)
    if data["endpoint"] != "frequency" or data["unit"] != "Hz":
        raise ValueError("expected the Energy-Charts frequency series in Hz")

    samples = {}
    previous = None
    for row in data["data"]:
        time = datetime.fromisoformat(row["timestamp"].replace("Z", "+00:00"))
        if time.utcoffset() != timezone.utc.utcoffset(time) or time.microsecond:
            raise ValueError("expected whole-second UTC timestamps")
        second = int(time.timestamp())
        if previous is not None and second <= previous:
            raise ValueError("reference timestamps must be strictly increasing")
        previous = second
        frequency = row["values"]["frequency"]
        if frequency is None:
            continue
        if not math.isfinite(frequency) or frequency <= 0:
            raise ValueError(f"invalid grid frequency at {time.isoformat()}")
        samples[second] = frequency
    if not samples:
        raise ValueError("reference contains no usable measurements")
    return samples


def write_wavs(output, frequencies):
    noise = random.Random(SEED)
    phase = 0.0
    tone_phase = 0.0
    tone_step = math.tau * 50 * HARMONIC / RATE_HZ
    # Each pair of reference readings defines one second of linear drift.
    sample_block = struct.Struct(f"<{RATE_HZ}h")
    with (
        wave.open(str(output / "drifting.wav"), "wb") as drifting,
        wave.open(str(output / "noise.wav"), "wb") as noise_only,
        wave.open(str(output / "steady.wav"), "wb") as steady,
    ):
        for wav in (drifting, noise_only, steady):
            wav.setparams((1, 2, RATE_HZ, 0, "NONE", "not compressed"))
        for left, right in zip(frequencies, frequencies[1:]):
            drifting_samples = []
            noise_samples = []
            steady_samples = []
            for sample in range(RATE_HZ):
                background = noise.randrange(-2048, 2048)
                drifting_samples.append(round(4096 * math.sin(phase)) + background)
                noise_samples.append(background)
                steady_samples.append(round(4096 * math.sin(tone_phase)) + background)
                hz = left + (right - left) * (sample + 0.5) / RATE_HZ
                phase = (phase + math.tau * hz * HARMONIC / RATE_HZ) % math.tau
                tone_phase = (tone_phase + tone_step) % math.tau
            drifting.writeframesraw(sample_block.pack(*drifting_samples))
            noise_only.writeframesraw(sample_block.pack(*noise_samples))
            steady.writeframesraw(sample_block.pack(*steady_samples))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference_json", type=Path, help="Energy-Charts v2 frequency response")
    parser.add_argument("output", type=Path, help="new directory for the CSV and WAV files")
    parser.add_argument("--offset-s", type=int, default=917, help="clip offset in seconds")
    args = parser.parse_args()

    try:
        if args.offset_s < 0:
            raise ValueError("the clip offset must be nonnegative")
        reference = read_reference(args.reference_json)
        start = min(reference) + args.offset_s
        frequencies = [reference[second] for second in range(start, start + DURATION_S + 1)]
        args.output.mkdir()
        with (args.output / "reference.csv").open("w", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, lineterminator="\n")
            writer.writerow(("unix_s", "frequency_hz"))
            writer.writerows(reference.items())
        write_wavs(args.output, frequencies)
        truth = {
            "synthetic": True,
            "start_unix_s": start,
            "duration_s": DURATION_S,
            "harmonic": HARMONIC,
        }
        (args.output / "ground-truth.json").write_text(
            json.dumps(truth, indent=2) + "\n", encoding="utf-8"
        )
    except KeyError as error:
        parser.exit(1, f"missing reference field or clip second {error}\n")
    except (OSError, TypeError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
