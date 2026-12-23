"""Exercise the image launcher with a synthetic clock and no hardware."""
import gzip
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1] / "image/common/rootfs/usr"


class LaunchTests(unittest.TestCase):
    def run_launcher(self, setup=0, video=0, association=0, address=0):
        with tempfile.TemporaryDirectory() as work:
            script = (ROOT / "libexec/video-sync-player").read_text()
            script = script.replace("/run/video-sync", "run").replace("/data/", "data/")
            script = script.replace("/usr/libexec/video-sync-splash", "splash")
            script = script.replace("/sys/class/net/wlan0/carrier", "carrier")
            script = script.replace("exec start-stop-daemon", "echo started; exit 0; start-stop-daemon")
            # Use a static coordinator to exercise the existing Wi-Fi gate.
            stubs = f"""
mkdir -p data/media run
echo host >data/coordinator
echo wifi >data/wpa_supplicant.conf
tick=0
refresh() {{
    if [ "$tick" -ge {setup} ]; then echo a >data/node; fi
    if [ "$tick" -ge {video} ]; then echo clip >data/media/loop.mp4; fi
    if [ "$tick" -ge {association} ]; then echo 1 >carrier; else echo 0 >carrier; fi
}}
sleep() {{
    tick=$((tick + $1))
    [ "$tick" -lt 120 ] || exit 1
    refresh
}}
ip() {{
    if [ "$tick" -ge {address} ]; then echo ' inet 10.0.0.2 scope global wlan0'; fi
}}
splash() {{ echo "$tick $1"; }}
refresh
"""
            result = subprocess.run(["sh", "-c", stubs + script], cwd=work,
                                    capture_output=True, check=True, text=True, timeout=5)
            return result.stdout.splitlines()

    def test_short_failures_and_changes_restart_grace(self):
        self.assertEqual(self.run_launcher(14, 28, 44, 58), ["started"])

    def test_sustained_faults_and_recovery(self):
        self.assertEqual(self.run_launcher(16, 32, 50, 66), [
            "15 setup-error", "16 boot-splash", "31 video-error", "32 boot-splash",
            "49 wifi-error", "50 boot-splash", "65 dhcp-error", "66 boot-splash", "started",
        ])

    def test_installed_cards_match_framebuffer_geometry(self):
        for name in ("setup", "video", "network", "wifi", "dhcp", "display"):
            data = gzip.decompress((ROOT / f"share/video-sync/{name}-error.ppm.gz").read_bytes())
            header = b"P6\n480 270\n255\n"
            self.assertTrue(data.startswith(header))
            self.assertEqual(len(data), len(header) + 480 * 270 * 3)
