import argparse
import json
import math
from fractions import Fraction
from pathlib import Path


def stats(values):
    ordered = sorted(values)
    if not ordered:
        return dict(median=None, p95=None, p99=None, maximum=None)
    def percentile(p):
        return ordered[max(0, math.ceil(len(ordered) * p) - 1)]
    return dict(median=percentile(.5), p95=percentile(.95), p99=percentile(.99), maximum=ordered[-1])


def analyze(paths, threshold=33, min_coverage=.99):
    nodes, errors = {}, []
    configs = []
    for path in paths:
        try:
            records = [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]
        except (OSError, ValueError) as error:
            errors.append(f"{path}: unreadable observations: {error}")
            continue
        prepared = [r for r in records if r["event"] == "prepared"]
        complete = [r for r in records if r["event"] == "complete"]
        if len(prepared) != 1 or len(complete) != 1:
            errors.append(f"{path}: missing preparation/completion record")
            continue
        node = prepared[0]["node"]
        if node in nodes:
            errors.append(f"duplicate node: {node}")
            continue
        config = prepared[0]["config"]
        configs.append(config)
        expected = math.ceil(config["duration"] * Fraction(config["fps"]))
        frames = [r for r in records if r["event"] == "frame"]
        by_frame = {r["absolute_frame"]: r for r in frames}
        if len(by_frame) != len(frames):
            errors.append(f"{node}: duplicate frame records")
        if any(r["session_id"] != config["session_id"] or r["node"] != node or
               not 0 <= r["absolute_frame"] < expected for r in frames):
            errors.append(f"{node}: invalid frame identity")
        coverage = len(by_frame) / expected
        lateness = [abs(r["error_ms"]) for r in frames]
        if coverage < min_coverage:
            errors.append(f"{node}: frame coverage {coverage:.1%} below {min_coverage:.1%}")
        if not lateness or max(lateness) > threshold:
            errors.append(f"{node}: delivery deadline exceeded {threshold} ms")
        nodes[node] = dict(frames=by_frame, coverage=coverage, expected=expected,
            dropped=sum(r["dropped"] for r in frames), delivery_error_ms=stats(lateness),
            clock_error_ms=stats([abs(r["clock_error_ms"]) for r in frames]),
            maximum_sync_age_s=max([r["sync_age_s"] for r in frames], default=None),
            measurement=prepared[0]["measurement"])
    if len(nodes) < 2:
        errors.append("at least two complete, distinct nodes are required")
    if configs and any(c != configs[0] for c in configs):
        errors.append("nodes did not share the same session configuration")
    measurements = {n["measurement"] for n in nodes.values()}
    if len(measurements) > 1:
        errors.append("cannot compare different measurement types")
    common = set.intersection(*(set(n["frames"]) for n in nodes.values())) if nodes else set()
    skews, boundaries = [], []
    for frame in sorted(common):
        timestamps = [n["frames"][frame]["oracle"] for n in nodes.values()]
        skew = (max(timestamps) - min(timestamps)) * 1000
        skews.append(skew)
        frame_count = configs[0]["frames"]
        if frame >= frame_count - 1 and frame % frame_count in (0, 1, frame_count - 1):
            boundaries.append(skew)
    expected = max([n["expected"] for n in nodes.values()], default=1)
    if len(common) / expected < min_coverage:
        errors.append("insufficient corresponding-frame coverage")
    violations = sum(s > threshold for s in skews)
    if violations:
        errors.append(f"{violations} corresponding frames exceeded {threshold} ms skew")
    for node in nodes.values():
        del node["frames"]
    return dict(passed=not errors, measurement=sorted(measurements),
        scope="same-host software oracle; not HDMI presentation or physical Wi-Fi proof",
        threshold_ms=threshold, corresponding_frames=len(common),
        corresponding_coverage=len(common) / expected,
        skew_ms=stats(skews), loop_boundary_samples=len(boundaries),
        loop_boundary_skew_ms=stats(boundaries),
        violations=violations, nodes=nodes, errors=errors)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--output", type=Path, default=Path("artifacts/report.json"))
    parser.add_argument("--threshold-ms", type=float, default=33)
    args = parser.parse_args()
    result = analyze(args.paths, args.threshold_ms)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["passed"] else 1)


if __name__ == "__main__":
    main()
