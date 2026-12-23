"""Generate 120-frame test loops and check their counters in 1080p HDMI recordings."""
import argparse
import json
import subprocess
from fractions import Fraction
from pathlib import Path

RATES = ("24000/1001", "24", "25", "30000/1001", "30")
FRAMES = 120


def generate(directory):
    directory.mkdir(parents=True, exist_ok=True)
    # Seven bits, least significant at left. Guard bands avoid compression edges.
    bars = ",".join(
        f"drawbox=x={220 + bit * 210}:y=360:w=155:h=360:color=white:t=fill:"
        f"enable='bitand(n,{1 << bit})'" for bit in range(7))
    for rate in RATES:
        name = rate.split("/")[0] + ".mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-n", "-loglevel", "error", "-f", "lavfi", "-i",
            f"color=c=0x224477:s=1920x1080:r={rate}", "-vf", bars,
            "-frames:v", str(FRAMES), "-c:v", "libx264", "-preset", "ultrafast",
            "-bf", "0", "-g", "24", "-pix_fmt", "yuv420p", str(directory / name)
        ], check=True)


def analyse(samples, expected):
    changes = 0
    wraps = 0
    gaps = []
    for index, (a, b) in enumerate(zip(samples, samples[1:]), 1):
        if a == b:
            continue  # A USB capture can sample the same HDMI frame repeatedly.
        changes += 1
        if b != (a + 1) % FRAMES:
            gaps.append(dict(sample=index, previous=a, current=b))
        elif b == 0:
            wraps += 1
    return dict(samples=len(samples), changes=changes, expected=expected, wraps=wraps,
                gaps=gaps, passed=bool(wraps and not gaps and abs(changes - expected) <= 2))


def check(folder, rate):
    report = json.loads((folder / "report.json").read_text())
    results = {}
    for feed in ("A", "B"):
        raw = subprocess.check_output([
            "ffmpeg", "-loglevel", "error", "-i", str(folder / feed / "video.mp4"),
            "-vf", "crop=1470:80:192:500,scale=7:1:flags=area,format=gray",
            "-vsync", "0", "-f", "rawvideo", "-"])
        samples = [sum(1 << bit for bit, value in enumerate(raw[i:i + 7]) if value > 140)
                   for i in range(0, len(raw), 7)]
        results[feed] = analyse(samples, round(report["duration_s"] * Fraction(rate)))
    print(json.dumps(results, indent=2))
    return report["success"] and all(result["passed"] for result in results.values())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("generate").add_argument("directory", type=Path)
    capture = commands.add_parser("check")
    capture.add_argument("directory", type=Path)
    capture.add_argument("rate", choices=RATES)
    args = parser.parse_args()
    if args.action == "generate":
        generate(args.directory)
    else:
        raise SystemExit(0 if check(args.directory, args.rate) else 1)
