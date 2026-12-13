#!/usr/bin/env python3
"""Remote half of pi_pair.py; stdlib only, bounded children, no clock changes."""
import csv
import hashlib
import json
from pathlib import Path
import select
import socket
import subprocess
import sys
import time


def emit(record):
    print(json.dumps(record), flush=True)


def clock_sample():
    before = time.monotonic()
    realtime = time.time_ns() / 1e9
    after = time.monotonic()
    return dict(event="clock_sample", before=before, after=after, realtime=realtime)


def tracking():
    before = time.monotonic()
    result = subprocess.run(["chronyc", "-c", "tracking"], capture_output=True,
                            text=True, timeout=2, check=True)
    after = time.monotonic()
    fields = next(csv.reader([result.stdout.strip()]))
    if len(fields) != 14:
        raise ValueError("unexpected chronyc tracking CSV layout")
    return dict(event="chrony_sample", before=before, after=after,
                system_offset=float(fields[4]), frequency_ppm=float(fields[7]),
                skew_ppm=float(fields[9]), root_delay=float(fields[10]),
                root_dispersion=float(fields[11]), stratum=int(fields[2]),
                reference_time=float(fields[3]), leap=fields[13], raw=result.stdout.strip())


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def disconnected(timeout):
    ready, _, _ = select.select([sys.stdin], [], [], timeout)
    return bool(ready) and not sys.stdin.buffer.read(1)


def main(config):
    root = Path.home() / "video-sync"
    binary = (root / "current/video-sync").resolve(strict=True)
    if config["role"] == "preflight":
        if subprocess.run(["pgrep", "-x", "video-sync"], capture_output=True).returncode == 0:
            raise RuntimeError("video-sync already running; refusing to interfere")
        emit(dict(event="preflight", ipv4=socket.gethostbyname(config["connect_host"]), binary=str(binary),
                  sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                  clock=tracking(), calibration=clock_sample()))
        return 0
    out = root / "artifacts" / config["run"] / config["session"]
    out.mkdir(parents=True, exist_ok=True)
    if config["role"] == "coordinator":
        with (out / "coordinator.log").open("x") as log:
            process = subprocess.Popen([str(binary), "coordinator", "--listen", "0.0.0.0:0",
                "--duration", str(config["duration"])], stdout=subprocess.PIPE, stderr=log, text=True)
            try:
                if not select.select([process.stdout], [], [], 10)[0]:
                    raise RuntimeError("coordinator did not announce a port")
                line = process.stdout.readline()
                log.write(line)
                log.flush()
                print(line, end="", flush=True)
                deadline = time.monotonic() + config["duration"] + 100
                while process.poll() is None and time.monotonic() < deadline:
                    if disconnected(.25):
                        break
            finally:
                stop(process)
                remaining = process.stdout.read()
                log.write(remaining)
                print(remaining, end="", flush=True)
        return 0
    node = config["node"]
    observations = out / (node + ".jsonl")
    if observations.exists():
        raise RuntimeError("refusing to replace existing observations")
    with (out / (node + "-clock.jsonl")).open("x") as telemetry:
        def sample():
            # Retain errors as evidence; the analyzer must refuse an unbounded pass.
            emit_record(clock_sample())
            try:
                emit_record(tracking())
            except Exception as error:
                emit_record(dict(event="clock_error", error=str(error), monotonic=time.monotonic()))
            emit_record(clock_sample())

        def emit_record(record):
            telemetry.write(json.dumps(record) + "\n")
            telemetry.flush()
            emit(record)

        sample()
        with (out / (node + ".log")).open("x") as log:
            process = subprocess.Popen([str(binary), "player", "--node", node,
                "--coordinator", config["address"], "--startup-timeout", "60",
                "--backend", "gstreamer", "--decoder", config["decoder"],
                "--media", str(root / config["media"]), "--output", str(observations)],
                stdout=log, stderr=subprocess.STDOUT)
            try:
                deadline = time.monotonic() + config["duration"] + 80
                while process.poll() is None:
                    if time.monotonic() >= deadline:
                        raise TimeoutError("player exceeded bounded run duration")
                    if disconnected(1):
                        raise RuntimeError("controller disconnected")
                    sample()
            finally:
                stop(process)
                sample()
        if observations.exists():
            with observations.open() as records:
                for line in records:
                    print(line, end="")
        emit(dict(event="probe_complete", returncode=process.returncode,
                  player_log=(out / (node + ".log")).read_text(), binary=str(binary),
                  decoder=config["decoder"], media=config["media"]))
    return process.returncode


if __name__ == "__main__":
    raise SystemExit(main(json.loads(sys.argv[1])))
