import argparse
import json
import math
import threading
import time
from pathlib import Path

from .backends import Simulation, GstDecode
from .clock import ClockEstimate, VirtualClock
from .timeline import Timeline
from .wire import Link


def run(args):
    clock = VirtualClock(args.offset_ms, args.drift_ppm)
    estimate = ClockEstimate()
    link = Link(args.coordinator, args.delay_ms, args.jitter_ms, args.loss, args.seed)
    lock, stop = threading.Lock(), threading.Event()
    shared = dict(config=None, error=None)
    backend = Simulation() if args.backend == "simulate" else GstDecode(args.media, args.decoder)
    args.output.parent.mkdir(parents=True, exist_ok=True)

    def request(action, config=None):
        payload = dict(node=args.node, action=action)
        if config:
            payload.update({key: config[key] for key in ("session_id", "sequence", "fps", "frames")})
        before = clock.now()
        response = link.request(payload)
        after = clock.now()
        with lock:
            estimate.observe(before, response["received"], response["sent"], after)
        return response["config"]

    # PREPARE -> local decoder preroll -> READY -> future start. Bounded startup.
    deadline = time.monotonic() + args.startup_timeout
    config = None
    while config is None:
        if time.monotonic() > deadline:
            raise RuntimeError("coordinator unavailable before startup deadline")
        try:
            config = request("prepare")
        except OSError:
            time.sleep(0.1)
    try:
        backend.prepare(config)
        while "start" not in config:
            if time.monotonic() > deadline:
                raise RuntimeError("not all configured nodes became ready")
            try:
                config = request("ready", config)
            except OSError:
                pass
            time.sleep(0.1)
        shared["config"] = config
        session = config["session_id"]
        sequence = config["sequence"]

        def synchronize():
            while not stop.wait(0.2):
                try:
                    updated = request("poll")
                    if updated["session_id"] != session or updated["sequence"] != sequence:
                        with lock:
                            shared["error"] = "coordinator session changed; restart required"
                        return
                except OSError:
                    # Hold the last mapping during an outage; oscillator keeps running.
                    continue
                except Exception as error:
                    with lock:
                        shared["error"] = str(error)
                    return

        thread = threading.Thread(target=synchronize, daemon=True)
        thread.start()
        timeline = Timeline(config["start"], config["fps"], config["frames"])
        count = math.ceil(config["duration"] * config["fps"])
        previous = -1
        with args.output.open("w") as output:
            output.write(json.dumps(dict(event="prepared", node=args.node,
                measurement=backend.measurement, config=config,
                offset_ms=args.offset_ms, drift_ppm=args.drift_ppm)) + "\n")
            while True:
                with lock:
                    local = clock.now()
                    now = estimate.now(local)
                    rtt = estimate.rtt
                    age = local - estimate.last_update
                    error = shared["error"]
                if error:
                    raise RuntimeError(error)
                target = timeline.absolute_frame(now)
                if target >= count:
                    break
                if target < 0 or target <= previous:
                    due = timeline.due(max(0, previous + 1))
                    time.sleep(min(0.005, max(0.0001, due - now)))
                    continue
                backend.deliver(target)
                # Independent lab oracle, NEVER used by the synchronization algorithm.
                # Valid only for processes sharing one host/Linux VM monotonic clock.
                oracle = time.monotonic()
                with lock:
                    clock_error = estimate.now(clock.now()) - time.monotonic()
                loop, frame = timeline.position(target)
                record = dict(event="frame", node=args.node, session_id=session,
                    absolute_frame=target, loop=loop, frame=frame,
                    scheduled=timeline.due(target), oracle=oracle,
                    error_ms=(oracle - timeline.due(target)) * 1000,
                    clock_error_ms=clock_error * 1000,
                    rtt_ms=rtt * 1000, sync_age_s=age,
                    dropped=max(0, target - previous - 1), measurement=backend.measurement)
                output.write(json.dumps(record) + "\n")
                previous = target
                if target + 1 < count:
                    backend.prepare_ahead(target)
            output.write(json.dumps(dict(event="complete", node=args.node, total_frames=count)) + "\n")
        print(json.dumps(dict(event="complete", node=args.node, output=str(args.output))), flush=True)
    finally:
        stop.set()
        backend.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--node", required=True)
    parser.add_argument("--coordinator", default="127.0.0.1:9400")
    parser.add_argument("--offset-ms", type=float, default=0)
    parser.add_argument("--drift-ppm", type=float, default=0)
    parser.add_argument("--delay-ms", type=float, default=8)
    parser.add_argument("--jitter-ms", type=float, default=6)
    parser.add_argument("--loss", type=float, default=0.01)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--startup-timeout", type=float, default=30)
    parser.add_argument("--backend", choices=("simulate", "gstreamer"), default="simulate")
    parser.add_argument("--media", default="media/player-a.mp4")
    parser.add_argument("--decoder", choices=("avdec_h264", "v4l2h264dec"), default="avdec_h264")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if not 0 <= args.loss <= 1 or min(args.delay_ms, args.jitter_ms) < 0:
        parser.error("loss must be in [0,1]; delays must be nonnegative")
    run(args)


if __name__ == "__main__":
    main()
