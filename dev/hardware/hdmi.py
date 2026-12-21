"""Run a bounded dual HDMI capture against players already on screen."""

import argparse
import csv
import json
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path


def longest_run(rows, predicate, end):
    start = None
    longest = 0
    for row in rows:
        if predicate(row):
            if start is None:
                start = row["pts"]
        elif start is not None:
            longest = max(longest, row["pts"] - start)
            start = None
    return max(longest, end - start if start is not None else 0)


def analyse(rows, start, duration, drops, recording):
    if not rows:
        return {"frames": 0, "issues": ["no frames"]}
    end = start + duration
    times = [start] + [row["pts"] for row in rows] + [end]
    gaps = [b - a for a, b in zip(times, times[1:])]
    black = longest_run(rows, lambda r: r["mean_luma"] <= 20, end)
    still = longest_run(rows, lambda r: r["change"] < 5, end)
    encoded = sum(row["encoded"] for row in rows)
    fps = len(rows) / duration
    issues = []
    if min(gaps) < 0 or 0 in gaps[1:-1]:
        issues.append("invalid frame timestamps")
    if not 57 <= fps <= 63:
        issues.append("capture rate outside 60 fps ±5%")
    if max(gaps) > 0.1:
        issues.append("capture gap over 100 ms")
    if drops:
        issues.append("AVFoundation reported dropped frames")
    if recording and encoded != len(rows):
        issues.append("encoder missed frames")
    if black >= 1:
        issues.append("near-black picture for at least 1s")
    if still >= min(2, duration):
        issues.append("no significant motion")
    return dict(frames=len(rows), fps=round(fps, 3), drops=drops, encoded=encoded,
                max_gap_ms=round(max(gaps) * 1000, 2), longest_black_s=round(black, 3),
                longest_still_s=round(still, 3), issues=issues)


def inspect_feed(folder, start, duration, recording):
    with (folder / "frames.csv").open() as source:
        rows = [{key: float(value) if key == "pts" else int(value)
                 for key, value in row.items()} for row in csv.DictReader(source)]
    stats = analyse(rows, start, duration, int((folder / "drops.txt").read_text()), recording)
    stats["device"] = (folder / "device.txt").read_text()
    for name in ["snapshot.jpg"] + (["video.mp4"] if recording else []):
        path = folder / name
        if not path.is_file() or not path.stat().st_size:
            stats["issues"].append(f"missing {name}")
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["capture-snapshot", "capture-record", "hardware-qa"])
    parser.add_argument("--duration", type=int, default=10)
    args = parser.parse_args()
    recording = args.action != "capture-snapshot"
    duration = args.duration if recording else 1
    if not 1 <= duration <= 3600:
        parser.error("duration must be 1–3600 seconds")
    base = Path("artifacts/pi-runs")
    base.mkdir(parents=True, exist_ok=True)
    if recording and shutil.disk_usage(base).free < 3_000_000 * duration + 256_000_000:
        parser.error("insufficient free disk space for two recordings")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    root = Path(tempfile.mkdtemp(prefix=f"hdmi-{stamp}-", dir=base))
    print(f"Evidence: {root}", flush=True)
    result = subprocess.run(["target/hdmi-capture", "record" if recording else "snapshot",
                             str(duration), str(root)])
    report = dict(action=args.action, duration_s=duration, capture_exit=result.returncode, feeds={})
    failed = result.returncode != 0
    for label in ("A", "B"):
        try:
            start = float((root / "start.txt").read_text())
            stats = inspect_feed(root / label, start, duration, recording)
        except (OSError, ValueError, KeyError) as error:
            stats = {"issues": [str(error)]}
            failed = True
        report["feeds"][label] = stats
        print(label, json.dumps(stats))
        if args.action == "hardware-qa" and stats["issues"]:
            failed = True
    report["success"] = not failed
    (root / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
