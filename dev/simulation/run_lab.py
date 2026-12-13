#!/usr/bin/env python3
"""Start three independent processes, retain logs, and fail on missing/late frames."""
import argparse
import os
from pathlib import Path
import socket
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from dev.simulation.report import analyze
import json


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--duration", type=float, default=15)
    parser.add_argument("--frames", type=int, default=90)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts" / "local")
    parser.add_argument("--backend", choices=("simulate", "gstreamer"), default="simulate")
    parser.add_argument("--rust-binary", type=Path, help="use an existing Rust binary instead of building")
    parser.add_argument("--decoder", choices=("avdec_h264", "v4l2h264dec", "avdec_h265", "v4l2slh265dec"), default="avdec_h264")
    parser.add_argument("--player-b-decoder", choices=("avdec_h264", "v4l2h264dec", "avdec_h265", "v4l2slh265dec"),
                        help="override the second player decoder for a mixed-codec lab")
    parser.add_argument("--outage-at", type=float, help="seconds after startup to pause coordinator (Unix)")
    parser.add_argument("--outage-for", type=float, default=2)
    args = parser.parse_args()
    if args.duration <= 0 or args.frames <= 0:
        parser.error("duration and frames must be positive")
    print(f"Rust {args.backend}: real TCP, no injected message delay/jitter/loss.", flush=True)
    if args.rust_binary:
        rust_binary = str(args.rust_binary.resolve())
        if not os.access(rust_binary, os.X_OK):
            parser.error("--rust-binary must name an executable")
    else:
        command = ["cargo", "build", "--locked"]
        if args.backend == "gstreamer":
            command += ["--features", "gstreamer"]
        subprocess.run(command, cwd=ROOT, check=True)
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT))
        rust_binary = str(Path(metadata["target_directory"]) / "debug" / "video-sync")
    args.output.mkdir(parents=True, exist_ok=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        address = f"127.0.0.1:{sock.getsockname()[1]}"
    processes, logs = [], []
    def spawn(name, subcommand, extra):
        log = (args.output / f"{name}.log").open("w")
        logs.append(log)
        command = [rust_binary, subcommand]
        proc = subprocess.Popen(command + extra,
                                cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
        processes.append(proc)
        return proc
    try:
        coordinator = spawn("coordinator", "coordinator", ["--listen", address,
            "--duration", str(args.duration), "--frames", str(args.frames)])
        players = []
        for name, offset, drift in [("player-a", 350, 80), ("player-b", -800, -120)]:
            (args.output / f"{name}.jsonl").unlink(missing_ok=True)
            decoder = (args.player_b_decoder if name == "player-b" else None) or args.decoder
            suffix = "-hevc" if decoder in ("avdec_h265", "v4l2slh265dec") else ""
            options = ["--node", name,
                "--coordinator", address, "--offset-ms", str(offset), "--drift-ppm", str(drift),
                "--output", str(args.output.resolve() / f"{name}.jsonl"),
                "--backend", args.backend, "--decoder", decoder,
                "--media", str(ROOT / "media" / f"{name}{suffix}.mp4")]
            players.append(spawn(name, "player", options))
        started = time.monotonic()
        paused_until = None
        injected = False
        while any(p.poll() is None for p in players):
            elapsed = time.monotonic() - started
            if args.outage_at is not None and elapsed >= args.outage_at and not injected:
                import signal
                coordinator.send_signal(signal.SIGSTOP)
                paused_until = time.monotonic() + args.outage_for
                injected = True
            if paused_until is not None and time.monotonic() >= paused_until:
                import signal
                coordinator.send_signal(signal.SIGCONT)
                paused_until = None
            if elapsed > args.duration + 40:
                raise RuntimeError("lab timed out; inspect player logs")
            if coordinator.poll() is not None:
                raise RuntimeError("coordinator exited; inspect coordinator.log")
            if any(p.poll() not in (None, 0) for p in players):
                raise RuntimeError(f"player failed; inspect {args.output}")
            time.sleep(.05)
        if any(p.returncode != 0 for p in players):
            raise RuntimeError(f"player failed; inspect {args.output}")
        result = analyze([args.output / f"{n}.jsonl" for n in ("player-a", "player-b")])
        (args.output / "report.json").write_text(json.dumps(result, indent=2) + "\n")
        print(json.dumps(result, indent=2))
        return 0 if result["passed"] else 1
    except Exception as error:
        result = analyze([args.output / f"{n}.jsonl" for n in ("player-a", "player-b")])
        result["passed"] = False
        result["errors"].append(str(error))
        (args.output / "report.json").write_text(json.dumps(result, indent=2) + "\n")
        print(json.dumps(result, indent=2))
        return 1
    finally:
        import signal
        for proc in processes:
            if proc.poll() is None:
                proc.send_signal(signal.SIGCONT)
                proc.terminate()
        for proc in processes:
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        for log in logs:
            log.close()


if __name__ == "__main__":
    raise SystemExit(main())
