# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

"""Search a one-second grid reference for an extracted ENF trace."""

import argparse
import csv
from dataclasses import dataclass, replace
from datetime import datetime, timezone
from functools import lru_cache
import json
import math
from pathlib import Path
import random
import statistics


# Experimental screening for this research workflow, not calibrated confidence.
MIN_READINGS = 24
MIN_TRACE_COVERAGE = 0.25
MIN_SPREAD_HZ = 0.002
MIN_REFERENCE_OVERLAP = 0.8
MIN_CORRELATION = 0.85
MIN_SCORE_GAP = 0.05
MIN_TRACE_SPAN_S = 170.0
# The residual may reach this multiple of the trace's own noise, and never
# needs to be below the floor.
RESIDUAL_FLOOR_HZ = 0.0025
MAX_RESIDUAL_OVER_NOISE = 1.5
MIN_NOISE_TRIPLETS = 8
NEIGHBOUR_LIMIT_S = 2.5
# The trace's deviations over the reference's, fitted at the candidate.
MIN_GAIN = 0.8
MAX_GAIN = 1.25
GRID_MIDPOINT_HZ = (50.0 + 60.0) / 2.0
# The window each trace reading is measured over, in seconds.
TRACE_WINDOW_S = 4
MAX_CANDIDATES = 5
REFINE_STEP_S = 0.05
# The start's uncertainty comes from traces rebuilt from the match with its
# own residuals, drawn in blocks so the overlap of neighbouring windows
# keeps its correlation, and searched again near the estimate.
UNCERTAINTY_REPLICATES = 100
UNCERTAINTY_BLOCK = 5
UNCERTAINTY_SPAN_S = 5
UNCERTAINTY_STEP_S = 0.1
UNCERTAINTY_SEED = 0x454E46


def read_series(path, time_columns, parse_time):
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.DictReader(stream, strict=True)
        fields = set(reader.fieldnames or ())
        time_fields = fields.intersection(time_columns)
        if len(time_fields) != 1 or "frequency_hz" not in fields:
            raise ValueError(f"{path}: expected {' or '.join(time_columns)} and frequency_hz")
        time_column = time_fields.pop()
        series = []
        for row in reader:
            try:
                time = parse_time(row[time_column])
                value = row["frequency_hz"].strip()
                hz = float(value) if value else None
                if not math.isfinite(time) or (series and time <= series[-1][0]):
                    raise ValueError("sample times must be finite and strictly increasing")
                if hz is not None and (not math.isfinite(hz) or hz <= 0):
                    raise ValueError("frequency must be positive and finite or empty")
            except (AttributeError, OverflowError, TypeError, ValueError) as error:
                raise ValueError(f"{path}:{reader.line_num}: {error}") from error
            series.append((time, hz))
    if not series:
        raise ValueError(f"{path}: no samples")
    return time_column, series


def reference_readings(series):
    return {time: hz for time, hz in series if hz is not None}


def hann_taps(fraction):
    """Weights of the reference seconds around a reading `fraction` past a second.

    The extractors measure each reading over a four-second Hann window, so the
    reference is averaged the same way, centred on the reading's own time.
    Interpolating a once-smoothed reference instead smoothed a reading between
    two seconds half again as much as one on a second, which moved the match
    with the readings' phase by up to a fifth of a second.
    """
    # A microsecond is far finer than any reading's timing, and lets the
    # weights be shared between the many starts a search scores.
    return _hann_taps(round(fraction, 6))


@lru_cache(maxsize=65536)
def _hann_taps(fraction):
    taps = []
    for offset in range(-TRACE_WINDOW_S // 2, TRACE_WINDOW_S // 2 + 1):
        distance = offset - fraction
        if abs(distance) < TRACE_WINDOW_S / 2:
            taps.append((offset, math.cos(math.pi * distance / TRACE_WINDOW_S) ** 2))
    total = sum(weight for _, weight in taps)
    return tuple((offset, weight / total) for offset, weight in taps)


def reference_value(second, taps, readings):
    """The Hann-weighted reference, or None when a second it needs is missing."""
    value = 0.0
    for offset, weight in taps:
        hz = readings.get(second + offset)
        if hz is None:
            return None
        value += weight * hz
    return value


@dataclass(frozen=True)
class Candidate:
    start_s: float
    correlation: float
    paired_readings: int
    centered_rms_hz: float
    gain: float

    def as_result(self, time_base):
        start = round(self.start_s, 3)
        time = {"start_elapsed_s": start}
        if time_base == "utc":
            stamp = datetime.fromtimestamp(start, timezone.utc)
            text = stamp.isoformat(timespec="milliseconds").replace("+00:00", "Z")
            time = {"start_unix_s": start, "start_utc": text}
        return {
            **time,
            "correlation": self.correlation,
            "paired_readings": self.paired_readings,
            "centered_rms_hz": self.centered_rms_hz,
            "gain": self.gain,
        }


def score_candidate(start, trace, reference, minimum_pairs):
    n = 0
    sum_x = sum_y = sum_xx = sum_yy = sum_xy = 0.0
    for whole, taps, x in trace:
        hz = reference_value(start + whole, taps, reference)
        if hz is None:
            continue
        y = hz - 50.0
        n += 1
        sum_x += x
        sum_y += y
        sum_xx += x * x
        sum_yy += y * y
        sum_xy += x * y
    if n < minimum_pairs:
        return None
    xx = sum_xx - sum_x * sum_x / n
    yy = sum_yy - sum_y * sum_y / n
    xy = sum_xy - sum_x * sum_y / n
    if xx <= 0 or yy < n * MIN_SPREAD_HZ**2:
        return None
    correlation = min(1.0, max(-1.0, xy / math.sqrt(xx * yy)))
    rms = math.sqrt(max(0.0, (xx + yy - 2 * xy) / n))
    return Candidate(start, correlation, n, rms, xy / yy)


def trace_noise(valid):
    """Estimate the trace's own white noise without the reference.

    Each reading is compared with the line through its neighbours, which the
    slow grid frequency follows closely over a few seconds. The error is
    scaled to the noise of one reading. Returns None with too few neighbours.
    """
    errors = []
    for (t0, x0), (t1, x1), (t2, x2) in zip(valid, valid[1:], valid[2:]):
        left, right = t1 - t0, t2 - t1
        if left > NEIGHBOUR_LIMIT_S or right > NEIGHBOUR_LIMIT_S:
            continue
        predicted = (right * x0 + left * x2) / (left + right)
        scale = math.sqrt(1 + (left * left + right * right) / (left + right) ** 2)
        errors.append((x1 - predicted) / scale)
    if len(errors) < MIN_NOISE_TRIPLETS:
        return None
    return math.sqrt(statistics.fmean(e * e for e in errors))


def prepare(valid, shift=0.0):
    # Split each reading time, moved by `shift`, into a whole second and the
    # reference weights around it.
    return [
        (whole := math.floor(time + shift), hann_taps(time + shift - whole), hz - 50.0)
        for time, hz in valid
    ]


def refine_start(peak, valid, grid, minimum_pairs, first_start, last_start):
    """Find the best start within one second of a whole-second peak."""
    scored = {}
    steps = round(1 / REFINE_STEP_S)
    for step in range(-steps, steps + 1):
        start = peak.start_s + step * REFINE_STEP_S
        if not first_start <= start <= last_start:
            continue
        whole = math.floor(start)
        candidate = score_candidate(whole, prepare(valid, start - whole), grid, minimum_pairs)
        if candidate is not None:
            scored[step] = replace(candidate, start_s=start)
    if not scored:
        return peak
    best = max(scored, key=lambda step: scored[step].correlation)
    if best - 1 not in scored or best + 1 not in scored:
        return scored[best]
    # A parabola through the best step and its neighbours places the maximum.
    left, middle, right = (scored[best + k].correlation for k in (-1, 0, 1))
    curvature = left - 2 * middle + right
    offset = 0.5 * (left - right) / curvature if curvature < 0 else 0.0
    start = scored[best].start_s + offset * REFINE_STEP_S
    whole = math.floor(start)
    candidate = score_candidate(whole, prepare(valid, start - whole), grid, minimum_pairs)
    if candidate is None or candidate.correlation < middle:
        return scored[best]
    return replace(candidate, start_s=start)


def score_at(start, valid, grid, minimum_pairs):
    whole = math.floor(start)
    candidate = score_candidate(whole, prepare(valid, start - whole), grid, minimum_pairs)
    return None if candidate is None else replace(candidate, start_s=start)


def reference_at(time, readings):
    whole = math.floor(time)
    return reference_value(whole, hann_taps(time - whole), readings)


def local_best(trace, around, grid, minimum_pairs):
    """The best start within the uncertainty span of `around`, or None at its edge."""
    coarse = {}
    for step in range(-UNCERTAINTY_SPAN_S, UNCERTAINTY_SPAN_S + 1):
        candidate = score_at(around + step, trace, grid, minimum_pairs)
        if candidate is not None:
            coarse[step] = candidate.correlation
    if not coarse:
        return None
    top = max(coarse, key=coarse.get)
    if top - 1 not in coarse or top + 1 not in coarse:
        return None
    fine = {}
    steps = round(1 / UNCERTAINTY_STEP_S)
    for step in range(-steps, steps + 1):
        candidate = score_at(around + top + step * UNCERTAINTY_STEP_S, trace, grid, minimum_pairs)
        if candidate is not None:
            fine[step] = candidate.correlation
    best = max(fine, key=fine.get)
    offset = 0.0
    if best - 1 in fine and best + 1 in fine:
        left, middle, right = fine[best - 1], fine[best], fine[best + 1]
        curvature = left - 2 * middle + right
        offset = 0.5 * (left - right) / curvature if curvature < 0 else 0.0
    return around + top + (best + offset) * UNCERTAINTY_STEP_S


def start_uncertainty(best, valid, grid, minimum_pairs):
    """The standard deviation of the start over traces rebuilt from the match.

    Each rebuilt trace is the reference at the estimate, scaled by the fitted
    gain, plus the match's own residuals drawn again in blocks. This covers
    the trace's noise and the shape of the reference near the match. It does
    not cover a bias shared by every replicate, such as the reference's
    timestamp convention. Returns None when a replicate's best start leaves
    the span searched, because the uncertainty is then wider than that span.
    """
    paired = [(t, hz, y) for t, hz in valid if (y := reference_at(best.start_s + t, grid)) is not None]
    x_mean = statistics.fmean(hz for _, hz, _ in paired)
    y_mean = statistics.fmean(y for *_, y in paired)
    fitted = [x_mean + best.gain * (y - y_mean) for *_, y in paired]
    residuals = [hz - f for (_, hz, _), f in zip(paired, fitted)]
    block = min(UNCERTAINTY_BLOCK, len(residuals))
    draw = random.Random(UNCERTAINTY_SEED)
    starts = []
    for _ in range(UNCERTAINTY_REPLICATES):
        noise = []
        while len(noise) < len(residuals):
            first = draw.randrange(len(residuals) - block + 1)
            noise.extend(residuals[first : first + block])
        trace = [(t, f + e) for (t, _, _), f, e in zip(paired, fitted, noise)]
        start = local_best(trace, best.start_s, grid, minimum_pairs)
        if start is None:
            return None
        starts.append(start)
    return statistics.pstdev(starts)


def distinct_candidates(scores):
    peaks = (
        candidate
        for time, candidate in scores.items()
        if all(
            peer is None or candidate.correlation >= peer.correlation
            for peer in (scores.get(time - 1), scores.get(time + 1))
        )
    )
    return sorted(peaks, key=lambda candidate: -candidate.correlation)[:MAX_CANDIDATES]


def assess(trace, reference, first_start, last_start, time_base):
    valid = [(time, hz) for time, hz in trace if hz is not None]
    spread = statistics.pstdev(hz for _, hz in valid) if len(valid) > 1 else None
    span = valid[-1][0] - valid[0][0] if valid else None
    result = {
        "status": "indeterminate",
        "time_base": time_base,
        "search_start_s": first_start,
        "search_end_s": last_start,
        "trace_windows": len(trace),
        "trace_readings": len(valid),
        "trace_span_s": span,
        "trace_spread_hz": spread,
        "trace_noise_hz": None,
        "estimate": None,
        "candidates": [],
    }
    if first_start > last_start:
        return {**result, "search_start_s": None, "search_end_s": None, "reason": "no_reference_coverage"}
    minimum = max(MIN_READINGS, math.ceil(MIN_TRACE_COVERAGE * len(trace)))
    if len(valid) < minimum:
        return {**result, "reason": "insufficient_trace"}
    if spread < MIN_SPREAD_HZ:
        return {**result, "reason": "insufficient_variation"}

    grid = reference_readings(reference)
    if grid:
        trace_hz = statistics.median(hz for _, hz in valid)
        reference_hz = statistics.median(grid.values())
        if (trace_hz < GRID_MIDPOINT_HZ) != (reference_hz < GRID_MIDPOINT_HZ):
            return {**result, "reason": "nominal_grid_mismatch"}

    noise = trace_noise(valid)
    result["trace_noise_hz"] = noise
    minimum_pairs = max(MIN_READINGS, math.ceil(MIN_REFERENCE_OVERLAP * len(valid)))
    prepared = prepare(valid)
    scores = {}
    for start in range(first_start, last_start + 1):
        candidate = score_candidate(start, prepared, grid, minimum_pairs)
        if candidate is not None:
            scores[start] = candidate
    # Rank the whole-second peaks again after placing each between seconds.
    whole_peaks = distinct_candidates(scores)
    ranked = sorted(
        (
            (refine_start(peak, valid, grid, minimum_pairs, first_start, last_start), peak)
            for peak in whole_peaks
        ),
        key=lambda pair: -pair[0].correlation,
    )
    # Adjacent coarse bins can refine to one maximum. Separate maxima remain
    # competitors even when they are only a few seconds apart.
    refined = []
    for peak, whole_peak in ranked:
        if all(abs(peak.start_s - peer.start_s) >= REFINE_STEP_S for peer, _ in refined):
            refined.append((peak, whole_peak))
    peaks = [peak for peak, _ in refined]
    result["candidates"] = [candidate.as_result(time_base) for candidate in peaks]
    if not peaks:
        return {**result, "reason": "no_comparable_reference"}
    if span < MIN_TRACE_SPAN_S:
        return {**result, "reason": "insufficient_duration"}
    best, whole_best = refined[0]
    if best.correlation < MIN_CORRELATION:
        return {**result, "reason": "weak_match"}
    if whole_best.start_s - 1 not in scores or whole_best.start_s + 1 not in scores:
        return {**result, "reason": "match_at_search_edge"}
    if len(peaks) > 1 and best.correlation - peaks[1].correlation < MIN_SCORE_GAP:
        return {**result, "reason": "ambiguous_match"}
    if not MIN_GAIN <= best.gain <= MAX_GAIN:
        return {**result, "reason": "gain_mismatch"}
    allowed = RESIDUAL_FLOOR_HZ
    if noise is not None:
        allowed = max(allowed, MAX_RESIDUAL_OVER_NOISE * noise)
    if best.centered_rms_hz > allowed:
        return {**result, "reason": "large_residual"}
    sigma = start_uncertainty(best, valid, grid, minimum_pairs)
    estimate = {**result["candidates"][0], "start_sigma_s": sigma}
    return {**result, "status": "candidate", "reason": None, "estimate": estimate}


def parse_bound(value, time_base):
    try:
        return int(value)
    except ValueError:
        if time_base != "utc":
            raise ValueError("relative search bounds must be whole seconds") from None
        stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
        if stamp.utcoffset() is None or stamp.microsecond:
            raise ValueError("use whole Unix seconds or an ISO time with an explicit zone")
        return int(stamp.timestamp())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path, help="CSV from enf_trace")
    parser.add_argument("reference", type=Path, help="CSV with unix_s or elapsed_s and frequency_hz")
    parser.add_argument("--start", help="first start time to search, inclusive")
    parser.add_argument("--end", help="last start time to search, inclusive")
    args = parser.parse_args()

    try:
        _, trace = read_series(args.trace, ("elapsed_s",), float)
        if trace[0][0] < 0:
            raise ValueError("trace elapsed time must be nonnegative")
        clock, reference = read_series(args.reference, ("unix_s", "elapsed_s"), int)
        time_base = "utc" if clock == "unix_s" else "relative"
        begin = reference[0][0]
        end = reference[-1][0] - math.ceil(trace[-1][0])
        start_bound = parse_bound(args.start, time_base) if args.start is not None else begin
        end_bound = parse_bound(args.end, time_base) if args.end is not None else reference[-1][0]
        if args.start is not None and args.end is not None and start_bound > end_bound:
            raise ValueError("search start must not be after search end")
        report = assess(trace, reference, max(begin, start_bound), min(end, end_bound), time_base)
        print(json.dumps(report, indent=2, allow_nan=False))
    except (csv.Error, OSError, OverflowError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
