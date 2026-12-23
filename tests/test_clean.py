import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from dev import clean


class CleanupTests(unittest.TestCase):
    def test_only_known_outputs_are_removed(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(clean, "ROOT", Path(tmp).resolve()):
            keep = ["installer/target/release/bundle/Installer.app/binary",
                    "installer/target/source.tar.xz", "media/clip.mp4",
                    "artifacts/boot-image/sdcard.img", "artifacts/releases/1/zero2w.img.gz",
                    "artifacts/pi-runs/report.json", "artifacts/local/custom.txt"]
            discard = ["target/debug/player", "installer/target/release/deps/lib",
                       "installer/target/debug/test", "dev/hardware/__pycache__/file.pyc",
                       "artifacts/local/report.json", "website/dist/index.html",
                       "website/node_modules/package/index.js"]
            for name in keep + discard:
                path = clean.ROOT / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            for action in [clean.builds, clean.development, clean.website]:
                action()
                action()
            for name in keep:
                self.assertTrue((clean.ROOT / name).is_file(), name)
            for name in discard:
                self.assertFalse((clean.ROOT / name).exists(), name)

    def test_symlinked_parent_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(clean, "ROOT", Path(tmp).resolve()):
            media = clean.ROOT / "media"
            (media / "dist").mkdir(parents=True)
            (clean.ROOT / "website").symlink_to(media)
            with self.assertRaises(SystemExit):
                clean.website()
            self.assertTrue((media / "dist").exists())
