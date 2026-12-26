"""Exercise the ARM updater in an isolated Docker chroot, with mock playback."""
import hashlib
import hmac
import json
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import uuid


def encode(obj):
    return json.dumps(obj, separators=(",", ":")).encode()


key = bytes(range(32))
transaction = str(uuid.uuid4())


def tag(obj):
    return hmac.new(key, encode(obj), "sha256").hexdigest()


def request(op, data=b"", reject=False):
    with socket.create_connection(("127.0.0.1", 9403), 5) as s:
        io = s.makefile("rb")
        q = dict(node="test", challenge=json.loads(io.readline()), nonce=str(uuid.uuid4()),
                 id=transaction, op=op)
        s.sendall(encode([q, tag(["ota", q])]) + b"\n" + data)
        body, signature = json.loads(io.readline())
        assert signature == tag(["ota-response", q, body])
        result = json.loads(body)
        assert ("Err" if reject else "Ok") in result, result
        return result.get("Ok")


def health(listener, version):
    with listener, listener.accept()[0] as s:
        s.sendall(b'"challenge"\n')
        q, signature = json.loads(s.makefile("rb").readline())
        assert signature == tag(["query", q])
        status = dict(session="mock", shared=True, position=dict(frame=12, paused=False, muted=False),
                      revision=1, pending=False, dropped=0, age=0, rtt=0, offset_ms=0,
                      delivery_ms=0, uptime=25, version=version)
        body = encode({"Ok": status}).decode()
        s.sendall(encode([body, tag(["response", q, body])]) + b"\n")


def smoke(root):
    signed = json.loads(Path("/image/release.json").read_text())
    version = json.loads(signed["manifest"])["version"]
    player = Path("/image/video-sync").read_bytes()
    shutil.copytree("/work/output/target", root, symlinks=True)
    for name in ["run/video-sync", "run/ota", "data/ota"]:
        (root / name).mkdir(parents=True, exist_ok=True)
    for name, value in [("etc/ota-version", "0.0.1"), ("data/node", "test"),
                        ("data/dashboard.key", key.hex()), ("dev/ota-slot", "2")]:
        (root / name).write_text(value)
    cmd = ["chroot", str(root), "/usr/bin/video-sync", "updater"]
    daemon = subprocess.Popen(cmd)
    dummy = subprocess.Popen(["sleep", "60"])
    try:
        # A disposable child stands in for the player. No host PID namespace or devices.
        proc = root / "proc" / str(dummy.pid)
        proc.mkdir(parents=True)
        (proc / "exe").symlink_to("/usr/bin/video-sync")
        (root / "run/video-sync/player.pid").write_text(str(dummy.pid))
        for _ in range(50):
            try:
                assert request("Check")["version"] == "0.0.1"
                break
            except ConnectionRefusedError:
                time.sleep(.1)
        request({"Begin": [dict(signed, signature="00"*64), "Player"]}, reject=True)
        begin = {"Begin": [signed, "Player"]}
        assert request(begin)["offset"] == 0
        request("Activate", reject=True)
        block = {"Block": [0, hashlib.sha256(player).hexdigest()]}
        request(block, bytes(len(player)), reject=True)
        assert request(block, player)["offset"] == len(player)
        assert request(begin)["offset"] == len(player)
        (root / "data/ota/pending").write_bytes(bytes(len(player)))
        request("Verify", reject=True)
        assert request(begin)["offset"] == 0
        request(block, player)
        request("Verify")
        request("Ready")
        assert request("Activate")["trial"]
        dummy.wait(timeout=3)
        assert (root / "run/ota/player").read_bytes() == player
        request("Confirm", reject=True)
        listener = socket.socket()
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", 9402))
        listener.listen()
        threading.Thread(target=health, args=(listener, version), daemon=True).start()
        assert not request("Confirm")["trial"]
        request(begin, reject=True)
        (root / "run/ota/player").unlink()
        subprocess.run(cmd + ["--restore"], check=True)
        assert (root / "run/ota/player").read_bytes() == player
        print("ARM player update, rejection, resume, trial, confirmation and restore passed")
    finally:
        for child in (daemon, dummy):
            child.terminate()
            child.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        smoke(Path(tmp) / "root")
