#!/usr/bin/env python3
"""Bounded, two-Pi hardware-decode timing test. No deployment or clock changes."""
import argparse
import concurrent.futures
from datetime import datetime, timezone
import json
import math
from pathlib import Path
import re
import selectors
import shlex
import subprocess
import sys
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from dev.hardware.pair_report import analyze

PROBE = (ROOT / "dev/hardware/pi_pair_probe.py").read_text()


def ssh(host, config, **kwargs):
    command = "python3 -u -c " + shlex.quote(PROBE) + " " + shlex.quote(json.dumps(config))
    return subprocess.Popen(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8",
                             host, command], **kwargs)


def close(process):
    # Closing the controlling pipe lets the remote wrapper stop its own child.
    if process.stdin and not process.stdin.closed:
        process.stdin.close()
    try:
        process.wait(timeout=12)
    except subprocess.TimeoutExpired:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def preflight(host):
    process = ssh(host, dict(role="preflight", connect_host=host.rsplit("@", 1)[-1]),
                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        stdout, stderr = process.communicate(timeout=15)
    except subprocess.TimeoutExpired:
        process.kill()
        process.communicate()
        raise RuntimeError(f"preflight timed out: {host}")
    if process.returncode:
        raise RuntimeError(f"preflight failed on {host}: {stderr}")
    record = json.loads(stdout)
    if record["clock"]["leap"] != "Normal":
        raise RuntimeError(f"Chrony is not synchronized on {host}")
    return record


def session(args, coordinator, run_id, out, hosts, metadata):
    dest = out / ("coordinator-" + coordinator)
    dest.mkdir()
    base = dict(run=run_id, session=dest.name, duration=args.duration)
    with (dest / "coordinator.log").open("w") as log:
        server = ssh(hosts[coordinator], dict(base, role="coordinator"),
                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, text=True)
        players = []
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(server.stdout, selectors.EVENT_READ)
                if not selector.select(15):
                    raise RuntimeError("coordinator startup timed out")
            line = server.stdout.readline()
            log.write(line)
            log.flush()
            port = json.loads(line)["address"].rsplit(":", 1)[1]
            address = metadata[coordinator]["ipv4"] + ":" + port
            print(f"Starting {args.duration:g}s decode session; coordinator={coordinator} {address}", flush=True)
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                def player(node):
                    config = dict(base, role="player", node="player-" + node, address=address,
                        decoder=getattr(args, "decoder_" + node), media=getattr(args, "media_" + node))
                    with (dest / ("player-" + node + ".jsonl")).open("w") as obs, (
                          dest / ("player-" + node + ".ssh.log")).open("w") as errors:
                        process = ssh(hosts[node], config, stdin=subprocess.PIPE, stdout=obs, stderr=errors)
                        players.append(process)
                        try:
                            return node, process.wait(timeout=args.duration + 100)
                        finally:
                            close(process)
                pending = {pool.submit(player, node) for node in ("a", "b")}
                codes = {}
                started = time.monotonic()
                try:
                    while pending:
                        done, pending = concurrent.futures.wait(pending, timeout=30,
                            return_when=concurrent.futures.FIRST_COMPLETED)
                        for future in done:
                            node, code = future.result()
                            codes[node] = code
                        if server.poll() is not None:
                            raise RuntimeError("coordinator exited during test")
                        if pending:
                            print(f"Coordinator {coordinator}: {time.monotonic() - started:.0f}s elapsed", flush=True)
                except BaseException:
                    # Release remote children before the executor waits on its workers.
                    for process in players: close(process)
                    raise
            report = analyze([dest / f"player-{node}.jsonl" for node in ("a", "b")])
            report["coordinator"] = coordinator
            report["exit_codes"] = codes
            if any(codes.values()):
                report["passed"] = False
                report["status"] = "failed"
                report["errors"].append("player SSH or remote probe failed")
            (dest / "report.json").write_text(json.dumps(report, indent=2) + "\n")
            print(json.dumps({k: report[k] for k in ("coordinator", "status", "nodes", "errors")}, indent=2), flush=True)
            if "skew_ms" in report:
                print(json.dumps({k: report[k] for k in ("skew_ms", "upper_bound_ms", "not_proven_under_threshold")}, indent=2), flush=True)
            return report
        finally:
            for process in players: close(process)
            close(server)
            log.write(server.stdout.read())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host-a", required=True)
    parser.add_argument("--host-b", required=True)
    parser.add_argument("--duration", type=float, default=300)
    parser.add_argument("--decoder-a", choices=("v4l2h264dec", "v4l2slh265dec"), default="v4l2h264dec")
    parser.add_argument("--decoder-b", choices=("v4l2h264dec", "v4l2slh265dec"), default="v4l2slh265dec")
    parser.add_argument("--media-a", default="media/player-a.mp4")
    parser.add_argument("--media-b", default="media/player-b-hevc.mp4")
    parser.add_argument("--coordinators", choices=("both", "a", "b"), default="both")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if not math.isfinite(args.duration) or not 0 < args.duration <= 3600:
        parser.error("duration must be finite and between 0 and 3600 seconds")
    hosts = dict(a=args.host_a, b=args.host_b)
    if len(set(hosts.values())) != 2:
        parser.error("two distinct SSH destinations are required")
    for host in hosts.values():
        if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_@.:-]*", host):
            parser.error("invalid SSH destination")
    for media in (args.media_a, args.media_b):
        path = Path(media)
        if path.is_absolute() or ".." in path.parts:
            parser.error("media must be relative to ~/video-sync")
    run_id = "pair-" + datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + uuid.uuid4().hex[:8]
    out = args.output or ROOT / "artifacts/pi-runs" / run_id
    out.mkdir(parents=True, exist_ok=False)
    metadata = {node: preflight(host) for node, host in hosts.items()}
    if metadata["a"]["ipv4"] == metadata["b"]["ipv4"]:
        raise RuntimeError("SSH destinations resolve to the same Pi address")
    (out / "preflight.json").write_text(json.dumps(metadata, indent=2) + "\n")
    (out / "configuration.json").write_text(json.dumps(dict(hosts=hosts, duration=args.duration,
        run=run_id, coordinators=args.coordinators, decoder_a=args.decoder_a, decoder_b=args.decoder_b,
        media_a=args.media_a, media_b=args.media_b), indent=2) + "\n")
    (out / "probe.py").write_text(PROBE)
    (out / "pair_report.py").write_text((ROOT / "dev/hardware/pair_report.py").read_text())
    print(f"Evidence: {out}", flush=True)
    coordinators = ("a", "b") if args.coordinators == "both" else (args.coordinators,)
    results = [session(args, coordinator, run_id, out, hosts, metadata) for coordinator in coordinators]
    summary = dict(passed=all(r["passed"] for r in results), sessions=results)
    (out / "report.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(f"Final report: {out / 'report.json'}", flush=True)
    return 0 if summary["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
