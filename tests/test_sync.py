import json
from pathlib import Path
import tempfile
import unittest

from videosync.clock import ClockEstimate, VirtualClock
from videosync.coordinator import State
from videosync.report import analyze
from videosync.timeline import Timeline


class TimelineTests(unittest.TestCase):
    def test_future_start_and_loop_have_no_reset(self):
        timeline = Timeline(100, 30, 90)
        self.assertEqual(timeline.absolute_frame(99), -30)
        self.assertEqual(timeline.position(timeline.absolute_frame(103)), (1, 0))
        self.assertEqual(timeline.position(90 * 10000 + 89), (10000, 89))
        self.assertAlmostEqual(timeline.due(900000), 30100)

    def test_invalid_timeline(self):
        with self.assertRaises(ValueError):
            Timeline(0, 30, 0)


class ClockTests(unittest.TestCase):
    def test_injected_oscillator_and_network_estimation(self):
        source = [100.0]
        clock = VirtualClock(750, 100, source=lambda: source[0])
        estimate = ClockEstimate()
        for _ in range(100):
            t1 = clock.now()
            source[0] += .008
            s2 = source[0]
            source[0] += .001  # processing is excluded from RTT
            s3 = source[0]
            source[0] += .008
            estimate.observe(t1, s2, s3, clock.now())
            self.assertLess(abs(estimate.now(clock.now()) - source[0]), .001)
            source[0] += .2
        self.assertGreater(clock.now() - source[0], .75)

    def test_step_is_bounded_and_holdover_advances(self):
        estimate = ClockEstimate()
        estimate.observe(0, .01, .01, .02)
        old = estimate.offset
        estimate.observe(1, 1.105, 1.105, 1.01)
        self.assertLessEqual(abs(estimate.offset - old), .00100001)
        self.assertAlmostEqual(estimate.now(11) - estimate.now(1), 10)
        self.assertFalse(estimate.observe(0, 0, 0, 2))


class ProtocolTests(unittest.TestCase):
    def setUp(self):
        self.state = State(["a", "b"], 30, 90, 15, 3)

    def ready(self, node):
        return dict(node=node, action="ready", **self.state.config)

    def test_barrier_and_duplicate_do_not_reschedule(self):
        self.assertNotIn("start", self.state.reply(self.ready("a"))["config"])
        first = self.state.reply(self.ready("b"))["config"]["start"]
        second = self.state.reply(self.ready("a"))["config"]["start"]
        self.assertEqual(first, second)

    def test_stale_and_incompatible_ready_do_not_start_session(self):
        for key, value in [("session_id", "stale"), ("sequence", 0), ("frames", 180), ("node", "stranger")]:
            request = self.ready("a")
            request[key] = value
            with self.assertRaises(ValueError):
                self.state.reply(request)
        self.assertFalse(self.state.ready)


class ReportTests(unittest.TestCase):
    def fixture(self, path, name, skew=0, missing=False, complete=True, late=0):
        config = dict(session_id="session", sequence=1, fps=30, frames=30, duration=2, start=100)
        records = [dict(event="prepared", node=name, config=config, measurement="scheduler_dispatch")]
        for i in range(60):
            if missing and i % 3 == 0:
                continue
            records.append(dict(event="frame", node=name, session_id="session", absolute_frame=i,
                oracle=100 + i / 30 + skew + late, error_ms=(skew + late) * 1000,
                clock_error_ms=0, sync_age_s=.2, dropped=0))
        if complete:
            records.append(dict(event="complete", node=name, total_frames=60))
        path.write_text("\n".join(json.dumps(r) for r in records))

    def test_report_catches_skew_missing_and_incomplete_nodes(self):
        with tempfile.TemporaryDirectory() as directory:
            a, b = Path(directory) / "a", Path(directory) / "b"
            self.fixture(a, "a")
            self.fixture(b, "b", skew=.002)
            self.assertTrue(analyze([a, b])["passed"])
            self.fixture(b, "b", skew=.04)
            self.assertFalse(analyze([a, b])["passed"])
            self.fixture(b, "b", missing=True)
            self.assertFalse(analyze([a, b])["passed"])
            self.fixture(b, "b", complete=False)
            self.assertFalse(analyze([a, b])["passed"])

    def test_identically_late_players_cannot_pass_by_zero_skew(self):
        with tempfile.TemporaryDirectory() as directory:
            a, b = Path(directory) / "a", Path(directory) / "b"
            self.fixture(a, "a", late=.05)
            self.fixture(b, "b", late=.05)
            report = analyze([a, b])
            self.assertFalse(report["passed"])
            self.assertEqual(report["skew_ms"]["maximum"], 0)


if __name__ == "__main__":
    unittest.main()
