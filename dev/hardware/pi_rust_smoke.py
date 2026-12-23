#!/usr/bin/env python3
"""One-Pi Rust decode/KMS smoke test; no physical presentation timing claims."""
import argparse
import json
import math
from pathlib import Path
from fractions import Fraction
import selectors
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--media", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--duration", type=float, default=15)
    parser.add_argument("--fps", choices=("24000/1001", "24", "25", "30000/1001", "30"), default="30")
    parser.add_argument("--frames", type=int, default=90)
    parser.add_argument("--backend", choices=("gstreamer", "kms"), default="gstreamer")
    parser.add_argument("--decoder", choices=("v4l2h264dec", "v4l2slh265dec"), default="v4l2h264dec")
    args = parser.parse_args()
    if args.frames <= 0:
        parser.error("frames must be positive")
    if not math.isfinite(args.duration) or not 0 < args.duration <= 3600:
        parser.error("duration must be finite and between 0 and 3600 seconds")
    # A run directory is evidence: never replace an earlier run.
    args.output.mkdir(parents=True, exist_ok=False)
    binary = str(args.binary.resolve())
    observations = args.output / "player-a.jsonl"
    result = {"passed": False, "backend": args.backend, "decoder": args.decoder,
              "scope": "single-Pi Rust hardware playback; no HDMI presentation timing measurement"}
    try:
        with (args.output / "coordinator.log").open("w") as server_log:
            server = subprocess.Popen([
                binary, "coordinator", "--listen", "127.0.0.1:0", "--nodes", "player-a",
                "--duration", str(args.duration), "--frames", str(args.frames), "--fps", args.fps,
            ], stdout=subprocess.PIPE, stderr=server_log, text=True)
            try:
                with selectors.DefaultSelector() as selector:
                    selector.register(server.stdout, selectors.EVENT_READ)
                    if not selector.select(timeout=10):
                        raise RuntimeError("coordinator did not announce its listening address")
                line = server.stdout.readline()
                server_log.write(line)
                server_log.flush()
                address = json.loads(line)["address"]
                with (args.output / "player-a.log").open("w") as player_log:
                    subprocess.run([
                        binary, "player", "--node", "player-a", "--coordinator", address,
                        "--backend", args.backend, "--decoder", args.decoder,
                        "--media", str(args.media.resolve()), "--startup-timeout", "60",
                        "--output", str(observations.resolve()),
                    ], stdout=player_log, stderr=subprocess.STDOUT,
                        check=True, timeout=args.duration + 75)
            finally:
                server.terminate()
                try:
                    remaining, _ = server.communicate(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    remaining, _ = server.communicate()
                server_log.write(remaining)
        records = [json.loads(line) for line in observations.read_text().splitlines()]
        prepared = [r for r in records if r["event"] == "prepared"]
        complete = [r for r in records if r["event"] == "complete"]
        frames = [r for r in records if r["event"] == "frame"]
        if len(prepared) != 1 or len(complete) != 1 or not frames:
            raise RuntimeError("missing preparation, frames, or completion")
        indices = [r["absolute_frame"] for r in frames]
        if indices != sorted(set(indices)):
            raise RuntimeError("duplicate or out-of-order frame indices")
        measurement = "kms_frame_submission" if args.backend == "kms" else "decoded_frame_delivery"
        if prepared[0]["measurement"] != measurement:
            raise RuntimeError("unexpected backend measurement")
        expected = math.ceil(args.duration * Fraction(args.fps))
        result.update(
            expected_frames=expected, delivered_frames=len(frames),
            dropped_frames=sum(r["dropped"] for r in frames),
            completed_loops=(indices[-1] + 1) // args.frames,
            maximum_delivery_error_ms=max(abs(r["error_ms"]) for r in frames),
            coverage=len(frames) / expected,
        )
        if result["coverage"] < .99 or indices[-1] >= expected:
            raise RuntimeError("less than 99% frame coverage or invalid frame index")
        if args.backend == "kms":
            summaries = [r["stats"] for r in records if r["event"] == "backend_complete"]
            if len(summaries) != 1:
                raise RuntimeError("missing display completion statistics")
            result["display"] = summaries[0]
            if summaries[0]["submitted"] != len(frames) or summaries[0]["sink_rendered"] < .99 * len(frames):
                raise RuntimeError("display sink rendered fewer than 99% of submitted frames")
        result["passed"] = True
    except Exception as error:
        result["error"] = str(error)
    (args.output / "report.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
