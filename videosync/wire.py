import json
import random
import socket
import time


class Link:
    """Portable application-message impairment, not a Wi-Fi radio simulation."""

    def __init__(self, address, delay_ms=0, jitter_ms=0, loss=0, seed=1):
        host, port = address.rsplit(":", 1)
        self.address = host, int(port)
        self.delay = delay_ms / 1000
        self.jitter = jitter_ms / 1000
        self.loss = loss
        self.rng = random.Random(seed)

    def delay_leg(self):
        time.sleep(max(0, self.delay + self.rng.uniform(-self.jitter, self.jitter)))
        if self.rng.random() < self.loss:
            raise OSError("injected message loss")

    def request(self, payload):
        self.delay_leg()
        with socket.create_connection(self.address, timeout=1) as sock:
            sock.settimeout(1)
            sock.sendall(json.dumps(payload).encode() + b"\n")
            with sock.makefile("rb") as stream:
                data = stream.readline(65537)
        self.delay_leg()
        if not data or len(data) > 65536:
            raise OSError("invalid response size")
        result = json.loads(data)
        if "error" in result:
            raise ValueError(result["error"])
        return result
