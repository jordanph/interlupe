import argparse
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from dev.hardware.pi_service import main, render


class ServiceTests(unittest.TestCase):
    def args(self, **overrides):
        values = dict(user="pi", node="player-b", root="/home/pi/video-sync",
                      coordinator="video-a.local:9400", media="media/player-a-hevc.mp4",
                      nodes="player-a,player-b", role="player", decoder="v4l2slh265dec", fps=30, frames=90)
        values.update(overrides)
        return argparse.Namespace(**values)

    def test_pi5_player_and_coordinator_have_explicit_production_contract(self):
        files = render(self.args(role="both"))
        player = files["video-sync-player.service"]
        self.assertIn("--continuous --summary", player)
        self.assertIn("--backend kms --decoder v4l2slh265dec", player)
        self.assertIn("--output /run/video-sync-player/health.jsonl", player)
        self.assertIn("Restart=always", player)
        self.assertIn("LogNamespace=video-sync", player)
        self.assertIn("--duration 0", files["video-sync-coordinator.service"])
        self.assertIn("Storage=volatile", files["journald.conf"])
        self.assertIn("RuntimeMaxUse=8M", files["journald.conf"])
        self.assertIn("systemctl enable video-sync-coordinator.service video-sync-player.service", files["install.sh"])

        install = files["install.sh"]
        self.assertIn("validate-media --media /home/pi/video-sync/media/player-a-hevc.mp4 "
                      "--decoder v4l2slh265dec --fps 30 --frames 90", install)
        self.assertLess(install.index("validate-media"), install.index("install -m"))
        self.assertNotIn("validate-media", player)

    def test_service_account_and_deployment_defaults(self):
        for options, user, root in (
            ([], "pi", "/home/pi/video-sync"),
            (["--host", "alice@video-a.local"], "alice", "/home/alice/video-sync"),
            (["--host", "alice@video-a.local", "--user", "player"], "player", "/home/player/video-sync"),
            (["--root", "/srv/video"], "pi", "/srv/video"),
        ):
            with self.subTest(options=options), tempfile.TemporaryDirectory() as out:
                with patch("sys.argv", ["pi_service.py", "render", "--output", out, *options]):
                    main()
                unit = (Path(out) / "video-sync-player.service").read_text()
                self.assertIn(f"User={user}\n", unit)
                self.assertIn(f"WorkingDirectory={root}\n", unit)

    def test_render_rejects_unit_argument_and_specifier_injection(self):
        for key, value in (("root", "/home/%u"), ("node", "a\\nExecStart=bad"),
                           ("coordinator", "host --backend simulate"), ("root", "relative/path")):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                render(self.args(**{key: value}))
