import json
import subprocess
import unittest
from unittest.mock import patch

from dev.media_validation import inspect


class MediaTests(unittest.TestCase):
    def fixture(self):
        return dict(streams=[dict(codec_name="h264", width=1280, height=720,
            avg_frame_rate="30/1", r_frame_rate="30/1")],
            frames=[dict(best_effort_timestamp_time=f"{i / 30:.6f}",
                key_frame=int(i % 60 == 0), pict_type="I" if i % 60 == 0 else "P") for i in range(90)])

    def inspect_fixture(self, data):
        with patch("dev.media_validation.subprocess.run", return_value=subprocess.CompletedProcess(
                args=[], returncode=0, stdout=json.dumps(data))):
            return inspect("fixture.mp4")

    def test_fractional_timestamps_and_keyframes(self):
        data = self.fixture()
        data["streams"][0].update(avg_frame_rate="24000/1001", r_frame_rate="24000/1001")
        for i, frame in enumerate(data["frames"]):
            frame.update(best_effort_timestamp_time=f"{i * 1001 / 24000:.6f}",
                         key_frame=int(i % 47 == 0))
        self.assertEqual(self.inspect_fixture(data)["fps"], "24000/1001")
        data["frames"][47]["key_frame"] = 0
        with self.assertRaisesRegex(ValueError, "every 47 frames"):
            self.inspect_fixture(data)

    def test_valid_timestamp_rounding_and_frame_count(self):
        result = self.inspect_fixture(self.fixture())
        self.assertEqual(result["frames"], 90)
        self.assertEqual(result["keyframes"], [0, 60])

    def test_long_final_keyframe_interval_rejected(self):
        data = self.fixture()
        data["frames"][60]["key_frame"] = 0
        with self.assertRaisesRegex(ValueError, "every 60 frames"):
            self.inspect_fixture(data)

    def test_average_rate_does_not_hide_variable_frame_timestamps(self):
        data = self.fixture()
        data["frames"][40]["best_effort_timestamp_time"] = "1.35"
        with self.assertRaisesRegex(ValueError, "non-constant"):
            self.inspect_fixture(data)

    def test_b_frames_and_nonzero_origin_rejected(self):
        data = self.fixture()
        data["frames"][2]["pict_type"] = "B"
        with self.assertRaisesRegex(ValueError, "B frames"):
            self.inspect_fixture(data)
        data = self.fixture()
        data["frames"][0]["best_effort_timestamp_time"] = "0.1"
        with self.assertRaisesRegex(ValueError, "nonzero"):
            self.inspect_fixture(data)

    def test_hevc_uses_the_same_alignment_contract(self):
        data = self.fixture()
        data["streams"][0]["codec_name"] = "hevc"
        self.assertEqual(self.inspect_fixture(data), self.inspect_fixture(self.fixture()))
        data["frames"][2]["pict_type"] = "B"
        with self.assertRaisesRegex(ValueError, "B frames"):
            self.inspect_fixture(data)

    def test_other_codecs_are_rejected(self):
        data = self.fixture()
        data["streams"][0]["codec_name"] = "vp9"
        with self.assertRaisesRegex(ValueError, "H.264 or HEVC"):
            self.inspect_fixture(data)
