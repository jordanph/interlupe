#!/usr/bin/env python3
"""Single-device decode/display baseline. This does not join a synchronized session."""
import argparse
import json
from pathlib import Path
import signal
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools.media_validation import inspect


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("media", type=Path)
    parser.add_argument("--mode", choices=("decode", "display"), default="decode")
    parser.add_argument("--decoder", choices=("v4l2h264dec", "avdec_h264"), default="v4l2h264dec")
    parser.add_argument("--duration", type=float, default=60)
    parser.add_argument("--realtime", action="store_true", help="pace decode-only output at video rate")
    args = parser.parse_args()
    import gi
    gi.require_version("Gst", "1.0")
    from gi.repository import Gst
    Gst.init(None)
    metadata = inspect(args.media)
    for name in (args.decoder, "kmssink" if args.mode == "display" else "fakesink"):
        if Gst.ElementFactory.find(name) is None:
            raise RuntimeError(f"missing GStreamer element {name}; inspect drivers/plugins; no automatic fallback")
    sink = "kmssink sync=true" if args.mode == "display" else (
        "fakesink name=output signal-handoffs=true sync=" + ("true" if args.realtime else "false"))
    pipeline = Gst.parse_launch("filesrc name=input ! qtdemux ! h264parse ! " + args.decoder +
                                " ! queue max-size-buffers=4 max-size-bytes=0 max-size-time=0 ! " + sink)
    pipeline.get_by_name("input").set_property("location", str(args.media.resolve()))
    counters = dict(decoded_frames=0, loops=0)
    if args.mode == "decode":
        def handoff(*unused):
            counters["decoded_frames"] += 1
        pipeline.get_by_name("output").connect("handoff", handoff)
    stopping = False
    def stop(*unused):
        nonlocal stopping
        stopping = True
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    started = time.monotonic()
    print(json.dumps(dict(event="probe_start", mode=args.mode, decoder=args.decoder,
                         metadata=metadata)), flush=True)
    try:
        if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
            raise RuntimeError("pipeline failed to start")
        bus = pipeline.get_bus()
        while not stopping and time.monotonic() - started < args.duration:
            message = bus.timed_pop_filtered(Gst.SECOND // 5, Gst.MessageType.ERROR | Gst.MessageType.EOS)
            if message is None:
                continue
            if message.type == Gst.MessageType.ERROR:
                raise RuntimeError(str(message.parse_error()))
            counters["loops"] += 1
            if not pipeline.seek_simple(Gst.Format.TIME, Gst.SeekFlags.FLUSH | Gst.SeekFlags.KEY_UNIT, 0):
                raise RuntimeError("loop seek failed")
    finally:
        pipeline.set_state(Gst.State.NULL)
    elapsed = time.monotonic() - started
    print(json.dumps(dict(event="probe_complete", elapsed_s=elapsed,
        decoded_fps=counters["decoded_frames"] / elapsed if args.mode == "decode" else None,
        measurement="decode handoff" if args.mode == "decode" else "unmeasured KMS output",
        **counters)), flush=True)


if __name__ == "__main__":
    main()
