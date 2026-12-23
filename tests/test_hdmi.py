import unittest

from dev.hardware.hdmi import analyse


class HDMIReportTests(unittest.TestCase):
    def setUp(self):
        self.frames = [dict(pts=100 + i / 60, mean_luma=100, change=30, encoded=1)
                       for i in range(180)]

    def report(self, drops=0, recording=True):
        return analyse(self.frames, 100, 3, drops, recording)

    def test_clean_capture(self):
        self.assertEqual(self.report()["issues"], [])
        self.assertEqual(self.report()["fps"], 60)

    def test_black_and_freeze_at_end(self):
        for row in self.frames[60:]:
            row.update(mean_luma=16, change=0)
        report = self.report()
        self.assertEqual(report["longest_still_s"], 2)
        self.assertEqual(report["longest_black_s"], 2)
        self.assertEqual(len(report["issues"]), 2)

    def test_brief_fade(self):
        for row in self.frames[5:45]:
            row.update(mean_luma=16, change=0)
        self.assertEqual(self.report()["issues"], [])

    def test_missing_frames_and_default_rate(self):
        self.frames = self.frames[::3]
        self.assertEqual(self.report()["fps"], 20)
        self.assertTrue(self.report()["issues"])
        self.frames.clear()
        self.assertEqual(self.report()["issues"], ["no frames"])

    def test_missing_edges_and_interior(self):
        for offset in (0, 80, 172):
            with self.subTest(offset=offset):
                rows = self.frames[:offset] + self.frames[offset+8:]
                report = analyse(rows, 100, 3, 0, True)
                self.assertGreater(report["max_gap_ms"], 100)
                self.assertTrue(report["issues"])

    def test_duplicate_timestamp(self):
        self.frames[1]["pts"] = 100
        self.assertTrue(self.report()["issues"])

    def test_encoder_and_capture_drops_are_distinct(self):
        self.frames[0]["encoded"] = 0
        self.assertEqual(len(self.report(drops=1)["issues"]), 2)
        self.assertEqual(self.report(recording=False)["issues"], [])


class RateMarkerTests(unittest.TestCase):
    def test_sampling_repeats_and_wrap_are_allowed(self):
        from dev.hardware.rate_markers import analyse as markers
        self.assertTrue(markers([118, 118, 119, 119, 119, 0, 0, 1], 3)["passed"])
        self.assertFalse(markers([118, 119, 0, 2], 4)["passed"])
        self.assertFalse(markers([118, 119, 0, 1], 30)["passed"])
        self.assertFalse(markers([0, 1, 2, 3], 3)["passed"])
