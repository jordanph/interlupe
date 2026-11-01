import argparse
import json
import socketserver
import threading
import time
import uuid


class State:
    def __init__(self, nodes, fps, frames, duration, lead):
        self.nodes = set(nodes)
        self.ready = set()
        self.lock = threading.Lock()
        self.config = dict(session_id=str(uuid.uuid4()), sequence=1,
                           fps=fps, frames=frames, duration=duration)
        self.lead = lead

    def reply(self, request):
        received = time.monotonic()
        with self.lock:
            if request.get("node") not in self.nodes:
                raise ValueError("unknown node")
            action = request.get("action")
            if action not in ("prepare", "ready", "poll"):
                raise ValueError("unknown action")
            if action == "ready":
                if request.get("session_id") != self.config["session_id"]:
                    raise ValueError("stale session")
                if request.get("sequence") != self.config["sequence"]:
                    raise ValueError("stale sequence")
                if (request.get("fps"), request.get("frames")) != (
                        self.config["fps"], self.config["frames"]):
                    raise ValueError("media timeline mismatch")
                self.ready.add(request["node"])
                if self.ready == self.nodes and "start" not in self.config:
                    self.config["start"] = time.monotonic() + self.lead
                    print(json.dumps(dict(event="start_scheduled", **self.config)), flush=True)
            return dict(config=dict(self.config), ready=sorted(self.ready),
                        received=received, sent=time.monotonic())


def serve(args):
    state = State(args.nodes.split(","), args.fps, args.frames, args.duration, args.lead)

    class Handler(socketserver.StreamRequestHandler):
        def handle(self):
            self.connection.settimeout(2)
            try:
                line = self.rfile.readline(65537)
                if len(line) > 65536:
                    raise ValueError("oversized request")
                result = state.reply(json.loads(line))
            except (ValueError, KeyError) as error:
                result = dict(error=str(error))
            except (OSError, TimeoutError):
                return
            try:
                self.wfile.write(json.dumps(result).encode() + b"\n")
            except OSError:
                pass

    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address = True
        daemon_threads = True

    host, port = args.listen.rsplit(":", 1)
    with Server((host, int(port)), Handler) as server:
        print(json.dumps(dict(event="listening", address=args.listen)), flush=True)
        server.serve_forever()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--listen", default="127.0.0.1:9400")
    parser.add_argument("--nodes", default="player-a,player-b")
    parser.add_argument("--fps", type=int, default=30)
    parser.add_argument("--frames", type=int, default=90)
    parser.add_argument("--duration", type=float, default=15)
    parser.add_argument("--lead", type=float, default=3)
    args = parser.parse_args()
    if min(args.fps, args.frames, args.duration, args.lead) <= 0:
        parser.error("timeline values must be positive")
    serve(args)


if __name__ == "__main__":
    main()
