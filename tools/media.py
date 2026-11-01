#!/usr/bin/env python3
import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools.media_validation import inspect


def main():
    parser = argparse.ArgumentParser(description="Create or validate short aligned 720p H.264 fixtures")
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("generate").add_argument("directory", type=Path)
    sub.add_parser("validate").add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    if args.action == "generate":
        args.directory.mkdir(parents=True, exist_ok=True)
        for name, pattern in [("player-a", "testsrc2"), ("player-b", "smptebars")]:
            # Never silently overwrite a user's media.
            subprocess.run(["ffmpeg", "-nostdin", "-n", "-f", "lavfi", "-i",
                f"{pattern}=size=1280x720:rate=30", "-frames:v", "90", "-an",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-profile:v", "baseline",
                "-level:v", "3.1", "-g", "30", "-keyint_min", "30", "-sc_threshold", "0",
                "-bf", "0", "-movflags", "+faststart", str(args.directory / f"{name}.mp4")], check=True)
        args.files = [args.directory / f"{n}.mp4" for n in ("player-a", "player-b")]
    metadata = [inspect(path) for path in args.files]
    if any(meta != metadata[0] for meta in metadata):
        raise ValueError("media differ in frame count, rate, dimensions, or keyframe positions")
    print(json.dumps(dict(files=[str(p) for p in args.files], metadata=metadata[0]), indent=2))


if __name__ == "__main__":
    main()
