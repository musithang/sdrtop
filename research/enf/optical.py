# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

"""Measure mains-driven flicker in stationary rolling-shutter video."""

import argparse
from bisect import bisect_left
import cmath
import csv
from fractions import Fraction
import json
import math
from pathlib import Path
import statistics
import subprocess
import sys


ROW_BANDS = 48
WINDOW_S = 4
HOP_S = 2
MIN_CONTRAST = 1.5  # 8-bit luminance levels
MAX_PHASE_RESIDUAL = 0.35  # radians
MAX_FLICKER_OFFSET_HZ = 1.5
# A least-squares line through timestamps rounded to the time base stays
# within about half a tick of them. Allow a little more for the fit itself.
CLOCK_TOLERANCE_TICKS = 0.6


def read_rows(path):
    probe = subprocess.run([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file,pipe", "-select_streams", "v:0",
        "-show_frames", "-show_streams", "-show_entries",
        "frame=best_effort_timestamp_time,width,height:stream=width,height,time_base", "-of", "json",
        path,
    ], check=True, stdout=subprocess.PIPE)
    info = json.loads(probe.stdout)
    streams = info.get("streams", [])
    frames = info.get("frames", [])
    if not streams or len(frames) < 2:
        raise ValueError("a video with timestamped frames is required")
    width = streams[0]["width"]
    height = streams[0]["height"]
    tick = float(Fraction(streams[0]["time_base"]))
    if height < 8 or any((f["width"], f["height"]) != (width, height) for f in frames):
        raise ValueError("video must have a fixed frame size and at least eight image rows")
    timestamps = [float(f["best_effort_timestamp_time"]) for f in frames]
    if not all(map(math.isfinite, timestamps)) or any(a >= b for a, b in zip(timestamps, timestamps[1:])):
        raise ValueError("video timestamps must be finite and strictly increasing")
    start = timestamps[0]
    bands = min(height, ROW_BANDS)
    pixels = subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-protocol_whitelist", "file,pipe", "-noautorotate",
        "-i", path, "-map", "0:v:0", "-filter_threads", "1", "-vf",
        f"format=gray,scale=1:{bands}:flags=area", "-fps_mode", "passthrough",
        "-pix_fmt", "gray", "-threads", "1", "-f", "rawvideo", "pipe:1",
    ], check=True, stdout=subprocess.PIPE).stdout
    if len(pixels) != len(timestamps) * bands:
        raise ValueError("decoded frames do not match the timestamp count")
    rows = [pixels[i:i + bands] for i in range(0, len(pixels), bands)]
    return [t - start for t in timestamps], rows, height, tick


def regular_clock(timestamps, tick):
    """Replace timestamps rounded to the time base with the frame clock behind them.

    A camera's frames follow its sensor clock, but a container stores each
    time rounded to its time base. At 1/600 s that rounding moves a frame by
    up to 0.83 ms, a fifth of a 120 Hz flicker cycle. Frames are numbered by
    the median interval, so a dropped frame keeps its place, and a straight
    line is fitted through them. Times that depart from the line by more than
    rounding explains are refused rather than smoothed.
    """
    gaps = [b - a for a, b in zip(timestamps, timestamps[1:])]
    period = statistics.median(gaps)
    index = [0]
    for gap in gaps:
        index.append(index[-1] + max(1, round(gap / period)))
    index_mean = statistics.fmean(index)
    time_mean = statistics.fmean(timestamps)
    slope = sum((k - index_mean) * (t - time_mean) for k, t in zip(index, timestamps)) / sum(
        (k - index_mean) ** 2 for k in index
    )
    clock = [time_mean + slope * (k - index_mean) for k in index]
    worst = max(abs(t - c) for t, c in zip(timestamps, clock))
    if worst > CLOCK_TOLERANCE_TICKS * tick:
        raise ValueError(
            f"frame times depart up to {worst * 1000:.3f} ms from a regular clock, more than "
            f"rounding to the {tick * 1000:.3f} ms time base explains; use --frame-clock pts"
        )
    return clock


def frame_phases(timestamps, rows, height, readout_s, exposure_s, flicker_hz):
    bands = len(rows[0])
    # Model each band at the centre of the sensor rows that contributed to it.
    centres = [((i + 0.5) * height / bands - height / 2) / (height - 1) for i in range(bands)]
    angles = [math.tau * flicker_hz * readout_s * pos for pos in centres]
    cosines = [math.cos(a) for a in angles]
    sines = [math.sin(a) for a in angles]
    cos_mean = statistics.fmean(cosines)
    sin_mean = statistics.fmean(sines)
    cosines = [v - cos_mean for v in cosines]
    sines = [v - sin_mean for v in sines]
    cc = sum(v * v for v in cosines)
    ss = sum(v * v for v in sines)
    cs = sum(c * s for c, s in zip(cosines, sines))
    determinant = cc * ss - cs * cs
    if determinant <= 1e-4 * (cc + ss)**2:
        raise ValueError("readout is too short to resolve the flicker phase across rows")
    background = [statistics.fmean(values) for values in zip(*rows)]

    phases = []
    for timestamp, frame in zip(timestamps, rows):
        centered = [value - base for value, base in zip(frame, background)]
        yc = sum(value * c for value, c in zip(centered, cosines))
        ys = sum(value * s for value, s in zip(centered, sines))
        phasor = complex((yc * ss - ys * cs) / determinant, (yc * cs - ys * cc) / determinant)
        time = timestamp + (readout_s + exposure_s) / 2
        phase = math.remainder(cmath.phase(phasor) - math.tau * flicker_hz * time, math.tau)
        phases.append((time, phase if abs(phasor) >= MIN_CONTRAST else None))
    return phases


def measure_window(samples, start, max_gap, nominal_hz):
    valid = [(time, phase) for time, phase in samples if phase is not None]
    if len(valid) < 8 or len(valid) < 0.9 * len(samples):
        return None, "insufficient_flicker_contrast"
    gaps = [right[0] - left[0] for left, right in zip(valid, valid[1:])]
    if max(start + WINDOW_S - valid[-1][0], valid[0][0] - start, *gaps) > max_gap:
        return None, "gap_in_usable_frames"

    center = start + WINDOW_S / 2
    fit = []
    previous = phase_unwrapped = valid[0][1]
    for time, phase in valid:
        phase_unwrapped += math.remainder(phase - previous, math.tau)
        previous = phase
        x = time - center
        weight = (1 + math.cos(math.tau * x / WINDOW_S)) / 2
        fit.append((x, phase_unwrapped, weight))
    weight_total = sum(w for _, _, w in fit)
    x_mean = sum(x * w for x, _, w in fit) / weight_total
    phase_mean = sum(p * w for _, p, w in fit) / weight_total
    variance = sum(w * (x - x_mean)**2 for x, _, w in fit)
    slope = sum(w * (p - phase_mean) * (x - x_mean) for x, p, w in fit) / variance
    residual = math.sqrt(sum(
        w * (p - phase_mean - slope * (x - x_mean))**2 for x, p, w in fit
    ) / weight_total)
    flicker_offset = slope / math.tau
    if residual > MAX_PHASE_RESIDUAL or abs(flicker_offset) > MAX_FLICKER_OFFSET_HZ:
        return None, "inconsistent_flicker_phase"
    return nominal_hz + flicker_offset / 2, ""


def measure(timestamps, rows, height, readout_s, exposure_s, nominal_hz):
    frame_gaps = [b - a for a, b in zip(timestamps, timestamps[1:])]
    if min(frame_gaps) < readout_s:
        raise ValueError("readout exceeds the shortest frame interval")
    if timestamps[-1] < WINDOW_S:
        raise ValueError("video is too short for a four-second measurement window")
    max_gap = min(2.5 * statistics.median(frame_gaps), 0.25 / MAX_FLICKER_OFFSET_HZ)
    phases = frame_phases(timestamps, rows, height, readout_s, exposure_s, 2 * nominal_hz)
    times = [time for time, _ in phases]
    for start in range(0, math.floor(times[-1] - WINDOW_S) + 1, HOP_S):
        lo = bisect_left(times, start)
        hi = bisect_left(times, start + WINDOW_S)
        hz, reason = measure_window(phases[lo:hi], start, max_gap, nominal_hz)
        yield start + WINDOW_S / 2, hz, reason


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("video", type=Path, help="local video in native top-to-bottom sensor orientation")
    parser.add_argument("--readout-ms", type=float, required=True, help="time between the first and last image row")
    parser.add_argument("--exposure-ms", type=float, required=True, help="fixed exposure duration per row")
    parser.add_argument("--nominal-hz", type=int, choices=(50, 60), default=50)
    parser.add_argument(
        "--frame-clock", choices=("regular", "pts"), default="regular",
        help="fit the regular frame clock behind rounded timestamps, or use them as stored",
    )
    args = parser.parse_args()
    for value in (args.readout_ms, args.exposure_ms):
        if not math.isfinite(value) or value <= 0:
            parser.error("readout and exposure must be positive finite times")
    try:
        path = args.video.resolve(strict=True)
        if not path.is_file():
            raise ValueError("video must be a local file")
        timestamps, rows, height, tick = read_rows(path)
        if args.frame_clock == "regular":
            timestamps = regular_clock(timestamps, tick)
        trace = measure(
            timestamps, rows, height, args.readout_ms / 1000, args.exposure_ms / 1000,
            args.nominal_hz,
        )
        writer = csv.writer(sys.stdout, lineterminator="\n")
        writer.writerow(("elapsed_s", "frequency_hz", "tone_sigma_hz", "reason"))
        for seconds, hz, reason in trace:
            writer.writerow((f"{seconds:.3f}", f"{hz:.9f}" if hz is not None else "", "", reason))
    except (OSError, subprocess.CalledProcessError, KeyError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
