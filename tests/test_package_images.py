import gzip
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class ImageReleaseTests(unittest.TestCase):
    def test_only_zero2w_is_packaged(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            image = bytearray(512)
            image[440:444] = (0x5653594E).to_bytes(4, "little")
            image[450:499:16] = bytes([12, 131, 131, 0])
            image[510:] = b"\x55\xaa"
            (root / "sdcard.img").write_bytes(image)
            (root / "sdcard.img.provisioning.sha256").write_text(hashlib.sha256(image).hexdigest())
            script = Path(__file__).resolve().parents[1] / "tools/package-images.py"
            subprocess.run([sys.executable, script, "1.0.0", "--input", root, "--output", root],
                           check=True, capture_output=True)
            release = root / "1.0.0"
            self.assertEqual({p.name for p in release.iterdir()}, {"manifest.json", "zero2w.img.gz"})
            manifest = json.loads((release / "manifest.json").read_text())
            self.assertEqual(list(manifest["boards"]), ["zero2w"])
            self.assertEqual(gzip.decompress((release / "zero2w.img.gz").read_bytes()), image)
