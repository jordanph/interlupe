"""Run the shipped slot selection shell logic with substitute devices and mounts."""
from pathlib import Path
import subprocess
import tempfile
import unittest


class BootTrials(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "data/ota").mkdir(parents=True)
        (self.root / "dev").mkdir()
        (self.root / "dev/watchdog").touch()
        init = (Path(__file__).resolve().parents[1] / "image/common/init").read_text()
        # Keep marker I/O, rename, arithmetic and the real mount arguments.
        init = init.replace("exec 0</dev/console 1>/dev/console 2>&1", "")
        init = init.replace("! -b /dev/mmcblk0p4", "1 = 0").replace("-c /dev/watchdog", "-f /dev/watchdog")
        init = init.replace("/dev/", "./dev/").replace("/data/", "./data/")
        init = init.replace("exec switch_root /new /sbin/init", "exit 0")
        self.script = """mount() { echo "$*"; }
umount() { :; }
sync() { :; }
""" + init

    def boot(self, slot):
        run = subprocess.run(["sh", "-c", self.script], cwd=self.root, capture_output=True,
                             check=True, text=True)
        self.assertIn(f"-t ext4 -o ro ./dev/mmcblk0p{slot} /new", run.stdout)
        self.assertEqual((self.root / "dev/ota-slot").read_text().strip(), str(slot))

    def test_trial_consumed_before_reboot_in_both_directions(self):
        self.boot(2)
        for active, standby in [(2, 3), (3, 2)]:
            (self.root / "data/ota/trial").write_text(f"{standby}\n")
            self.boot(standby)
            self.assertFalse((self.root / "data/ota/trial").exists())
            self.boot(active)
            (self.root / "data/ota/active").write_text(f"{standby}\n")
            self.boot(standby)

    def test_invalid_trial_and_missing_watchdog(self):
        for invalid in ["4", "2", "../data", ""]:
            (self.root / "data/ota/trial").write_text(invalid + "\n")
            self.boot(2)
        (self.root / "dev/watchdog").unlink()
        (self.root / "data/ota/trial").write_text("3\n")
        self.boot(2)
