"""Compare cross-Pi frame delivery using independent Chrony clock calibration.

Bounds are conditional on Chrony's reference/error estimates and ordinary clock
slewing <=1000 ppm. This is not an independent physical clock calibration.
"""
import bisect
import json
import math
from fractions import Fraction
from pathlib import Path

from dev.simulation.report import stats


MAX_GAP = 5.0
RATE_ALLOWANCE = .001  # 1000 ppm between clock-quality samples
MAPPING_ALLOWANCE = .001  # 1 ms allowance for unsampled mapping variation


def bracket(samples, t):
    times = [(s["before"] + s["after"]) / 2 for s in samples]
    i = bisect.bisect_right(times, t)
    if i == 0 or i == len(times):
        raise ValueError("frame lacks surrounding clock samples")
    left, right = samples[i - 1], samples[i]
    if times[i] - times[i - 1] > MAX_GAP:
        raise ValueError("clock sample gap exceeds five seconds")
    return left, right


def mapped_frame(frame, clocks, quality):
    t = frame["oracle"]
    left, right = bracket(clocks, t)
    offsets = [s["realtime"] - (s["before"] + s["after"]) / 2 for s in (left, right)]
    if abs(offsets[1] - offsets[0]) > .002:
        raise ValueError("system/monotonic clock mapping changed by more than 2 ms")
    # CLOCK_REALTIME and CLOCK_MONOTONIC share Linux's frequency corrections.
    # Bound calibration read latency and observed offset variation, without
    # adopting the player's coordinator clock estimator as measurement truth.
    mapping_error = MAPPING_ALLOWANCE + abs(offsets[1] - offsets[0]) + max(
        (s["after"] - s["before"]) / 2 for s in (left, right))
    qleft, qright = bracket(quality, t)
    bounds = []
    for sample in (qleft, qright):
        if sample["leap"] != "Normal" or not 1 <= sample["stratum"] <= 15:
            raise ValueError("Chrony is unsynchronized or handling a leap")
        if sample["after"] - sample["before"] > 2.5:
            raise ValueError("Chrony query took too long")
        if abs(sample["frequency_ppm"]) + sample["skew_ppm"] >= 1000:
            raise ValueError("Chrony frequency outside measurement allowance")
        if sample["root_delay"] < 0 or sample["root_dispersion"] < 0 or sample["skew_ppm"] < 0:
            raise ValueError("invalid Chrony error estimate")
        # Chrony's documented conditional UTC accuracy bound, plus allowance
        # for time between the query and this frame's delivery.
        age = max(abs(t - sample["before"]), abs(t - sample["after"]))
        bounds.append(abs(sample["system_offset"]) + sample["root_dispersion"]
                      + .5 * sample["root_delay"] + age * RATE_ALLOWANCE)
    return t + sum(offsets) / 2, mapping_error + max(bounds)


def analyze(paths, threshold_ms=33, min_coverage=.99):
    result = dict(passed=False, status="inconclusive", threshold_ms=threshold_ms,
        scope="physical Pi hardware-decoded frame delivery, not HDMI presentation",
        clock_basis="Chrony-synchronized CLOCK_REALTIME mapped from Linux CLOCK_MONOTONIC",
        assumptions="Chrony reference/error estimates valid; normal slewing <=1000 ppm; no hidden clock steps",
        mapping_allowance_ms=MAPPING_ALLOWANCE * 1000, max_sample_gap_s=MAX_GAP,
        errors=[], nodes={})
    errors, configs, mapped, frame_sets = result["errors"], [], [], []
    try:
        if len(paths) != 2:
            raise ValueError("exactly two nodes required")
        for path in paths:
            records = [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]
            # Reject non-finite values anywhere in telemetry before arithmetic.
            def finite(value):
                if isinstance(value, float) and not math.isfinite(value):
                    raise ValueError("non-finite telemetry")
                if isinstance(value, dict):
                    for v in value.values(): finite(v)
                if isinstance(value, list):
                    for v in value: finite(v)
            finite(records)
            prepared = [r for r in records if r["event"] == "prepared"]
            complete = [r for r in records if r["event"] == "complete"]
            probes = [r for r in records if r["event"] == "probe_complete"]
            if len(prepared) != 1 or len(complete) != 1 or len(probes) != 1 or probes[0]["returncode"] != 0:
                raise ValueError(f"{path}: missing successful preparation/completion")
            if prepared[0]["measurement"] != "decoded_frame_delivery":
                raise ValueError("hardware decode delivery observations required")
            if probes[0]["decoder"] not in ("v4l2h264dec", "v4l2slh265dec"):
                raise ValueError("hardware decoder required")
            node, config = prepared[0]["node"], prepared[0]["config"]
            if node in result["nodes"]:
                raise ValueError("duplicate node")
            configs.append(config)
            expected = math.ceil(config["duration"] * Fraction(config["fps"]))
            if expected <= 0 or config["frames"] <= 0 or complete[0]["total_frames"] != expected:
                raise ValueError("invalid session frame count")
            frames = [r for r in records if r["event"] == "frame"]
            indices = [r["absolute_frame"] for r in frames]
            if indices != sorted(set(indices)) or any(not 0 <= i < expected for i in indices):
                raise ValueError("duplicate, out-of-order, or invalid frame indices")
            if any(r["node"] != node or r["session_id"] != config["session_id"]
                   or r["measurement"] != "decoded_frame_delivery" for r in frames):
                raise ValueError("frame identity mismatch")
            if any(b["oracle"] <= a["oracle"] for a, b in zip(frames, frames[1:])):
                raise ValueError("non-increasing delivery timestamps")
            clocks = [r for r in records if r["event"] == "clock_sample"]
            quality = [r for r in records if r["event"] == "chrony_sample"]
            if any(r["event"] == "clock_error" for r in records):
                raise ValueError("clock-quality sampling failed")
            for samples in (clocks, quality):
                if any(s["before"] > s["after"] for s in samples) or any(
                    b["before"] < a["after"] for a, b in zip(samples, samples[1:])):
                    raise ValueError("invalid clock sample ordering")
            observations = {r["absolute_frame"]: mapped_frame(r, clocks, quality) for r in frames}
            mapped.append(observations)
            frame_sets.append(set(indices))
            node_summary = dict(frames=len(indices), expected_frames=expected,
                missing_frames=expected - len(indices), coverage=len(indices) / expected,
                reported_dropped=sum(r["dropped"] for r in frames),
                complete_loops=sum(all(i in observations for i in range(start, start + config["frames"]))
                    for start in range(0, expected - config["frames"] + 1, config["frames"])),
                decoder=probes[0]["decoder"], binary=probes[0]["binary"], media=probes[0]["media"],
                maximum_clock_bound_ms=max((u * 1000 for _, u in observations.values()), default=None),
                maximum_sync_age_s=max((r["sync_age_s"] for r in frames), default=None),
                clock_samples=len(clocks), chrony_samples=len(quality))
            result["nodes"][node] = node_summary
            if node_summary["coverage"] < min_coverage:
                errors.append(f"{node}: frame coverage below {min_coverage:.0%}")
        if configs[0] != configs[1]:
            raise ValueError("players did not share the same session")
        common = sorted(frame_sets[0] & frame_sets[1])
        if not common:
            raise ValueError("no corresponding frames")
        rows = []
        for i in common:
            ta, ua = mapped[0][i]
            tb, ub = mapped[1][i]
            skew = abs(tb - ta) * 1000
            uncertainty = (ua + ub) * 1000
            rows.append(dict(absolute_frame=i, signed_b_minus_a_ms=(tb - ta) * 1000,
                skew_ms=skew, uncertainty_ms=uncertainty,
                lower_bound_ms=max(0, skew - uncertainty), upper_bound_ms=skew + uncertainty))
        boundaries = [r for r in rows if r["absolute_frame"] >= configs[0]["frames"] - 1
                      and r["absolute_frame"] % configs[0]["frames"] in (0, 1, configs[0]["frames"] - 1)]
        result.update(session=configs[0], corresponding_frames=len(common),
            corresponding_coverage=len(common) / expected,
            skew_ms=stats([r["skew_ms"] for r in rows]),
            comparison_node_order=list(result["nodes"]),
            signed_second_minus_first_ms=dict(median=stats([r["signed_b_minus_a_ms"] for r in rows])["median"],
                minimum=min(r["signed_b_minus_a_ms"] for r in rows),
                maximum=max(r["signed_b_minus_a_ms"] for r in rows)),
            upper_bound_ms=stats([r["upper_bound_ms"] for r in rows]),
            maximum_uncertainty_ms=max(r["uncertainty_ms"] for r in rows),
            observed_over_threshold=sum(r["skew_ms"] > threshold_ms for r in rows),
            definitely_over_threshold=sum(r["lower_bound_ms"] > threshold_ms for r in rows),
            not_proven_under_threshold=sum(r["upper_bound_ms"] > threshold_ms for r in rows),
            loop_boundary_samples=len(boundaries),
            loop_boundary_skew_ms=stats([r["skew_ms"] for r in boundaries]),
            worst_frames=sorted(rows, key=lambda r: r["upper_bound_ms"], reverse=True)[:10])
        if len(common) / expected < min_coverage:
            errors.append("corresponding-frame coverage too low")
        if errors or result["definitely_over_threshold"]:
            result["status"] = "failed"
        elif result["not_proven_under_threshold"]:
            result["status"] = "inconclusive"
        else:
            result["status"] = "passed_with_clock_bounds"
            result["passed"] = True
    except (OSError, ValueError, KeyError, TypeError, IndexError) as error:
        errors.append(str(error))
    return result
