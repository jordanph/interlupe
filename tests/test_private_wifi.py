"""Run the appliance supervisor against simulated radios and an accelerated clock."""
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

LIBEXEC = Path(__file__).resolve().parents[1] / "image/common/rootfs/usr/libexec"
SCRIPT = (LIBEXEC / "video-sync-private-wifi").read_text()

# Each shell has its own working directory. A visibility file controls the
# radio partition. The actual supervisor still parses results and owns daemons.
RADIO = r"""
sleep() { /bin/sleep 0.025; }
ip() { echo "$*" >> ip.log; }
visible() {
    grep -qx "$1" visible && [ -f "../$1/ap" ]
}
iw() {
    if [ "$*" = "dev wlan0 scan dump" ]; then
        echo "  SSID: vs-ffffffffffff-1"
        echo "  SSID: vs-0123456789ab-200"
        for peer in 17 4 3 2 1; do
            if visible "$peer"; then echo "  SSID: vs-0123456789ab-$peer"; fi
        done
    fi
}
hostapd() {
    grep -qx "ssid=vs-0123456789ab-$rank" "$1" || exit 1
    echo "$rank" > ap
    exec /bin/sleep 30
}
hostapd_cli() {
    echo state=ENABLED
    if grep -qsx "$rank" ../*/client; then echo 'num_sta[0]=1'; else echo 'num_sta[0]=0'; fi
}
wpa_supplicant() {
    grep -qx "    ssid=\"vs-0123456789ab-$host\"" "$4" || exit 1
    exec /bin/sleep 30
}
wpa_cli() {
    if visible "$host" && [ ! -f reject ]; then
        echo "$host" > client
        echo wpa_state=COMPLETED
    fi
}
kill() {
    if [ "$1" != "-0" ]; then rm -f ap client; fi
    command kill "$@"
}
"""


class PrivateWifi(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.processes = {}
        self.addCleanup(self.stop_all)

    def stop_all(self):
        for rank in list(self.processes):
            self.stop(rank)

    def stop(self, rank):
        process = self.processes.pop(rank)
        process.terminate()
        process.wait(timeout=3)
        for name in ("ap", "client"):
            (self.root / str(rank) / name).unlink(missing_ok=True)

    def start(self, rank, peers=(1, 2, 3, 4), count=4):
        path = self.root / str(rank)
        path.mkdir(exist_ok=True)
        self.visibility(rank, peers)
        (path / "config").write_text(f"{rank} {count} 0123456789ab AU {'a'*64}\n")
        script = SCRIPT.replace("/data/private-wifi", "config").replace("/run/private-wifi", "run")
        self.processes[rank] = subprocess.Popen(
            ["sh", "-c", RADIO + script], cwd=path, env={"PATH": "/usr/bin:/bin"}
        )

    def visibility(self, rank, peers):
        (self.root / str(rank) / "visible").write_text("".join(f"{n}\n" for n in peers))

    def expect(self, host, *clients):
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            for process in self.processes.values():
                self.assertIsNone(process.poll())
            try:
                if (self.root / str(host) / "ap").exists() and all(
                    (self.root / str(n) / "client").read_text().strip() == str(host)
                    for n in clients
                ):
                    return
            except FileNotFoundError:
                pass
            time.sleep(0.02)
        self.fail(f"expected host {host} with clients {clients}")

    def test_seventeenth_player_can_host(self):
        self.start(17, count=17)
        self.expect(17)
        self.start(1, peers=(17,), count=17)
        self.expect(17, 1)

    def test_cold_start_host_loss_and_return(self):
        self.start(1)
        self.start(2)
        self.expect(1, 2)
        self.stop(1)
        self.expect(2)
        self.start(1)
        self.expect(2, 1)
        self.assertIn("addr add 10.42.0.2/24 dev wlan0", (self.root / "2/ip.log").read_text())
        self.assertEqual((self.root / "2/run/ap.conf").stat().st_mode & 0o777, 0o600)

    def test_second_first_then_client_loss(self):
        self.start(2)
        self.expect(2)
        self.start(1)
        self.expect(2, 1)
        self.stop(1)
        self.start(1)
        self.expect(2, 1)
        self.stop(2)
        self.expect(1)
        self.start(2)
        self.expect(1, 2)

    def test_isolated_hosts_converge(self):
        self.start(1, ())
        self.start(2, ())
        self.expect(1)
        self.expect(2)
        self.visibility(1, [2])
        self.visibility(2, [1])
        self.expect(1, 2)

    def test_populated_partitions_merge(self):
        self.start(1, [3])
        self.start(2, [4])
        self.expect(1)
        self.expect(2)
        self.start(3, [1])
        self.start(4, [2])
        self.expect(1, 3)
        self.expect(2, 4)
        for rank in self.processes:
            self.visibility(rank, [1, 2, 3, 4])
        self.expect(1, 2, 3, 4)

    def test_failed_authentication_does_not_block_hosting(self):
        self.start(1)
        self.expect(1)
        (self.root / "2").mkdir()
        (self.root / "2/reject").touch()
        self.start(2)
        self.expect(2)
        (self.root / "2/reject").unlink()
        self.expect(1, 2)
