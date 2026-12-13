import json
from pathlib import Path
import tempfile
import unittest

from dev.hardware.pair_report import analyze


class PairReportTests(unittest.TestCase):
    def fixture(self, path, node, epoch=0, skew=0, missing=False, clock_offset=0):
        config = dict(session_id="s", sequence=1, fps=30, frames=30, duration=2, start=100)
        records = []
        for t in (99, 100, 101, 102, 103):
            mono = t + epoch
            records.append(dict(event="clock_sample", before=mono - .00001,
                after=mono + .00001, realtime=1_800_000_000 + t + clock_offset))
            records.append(dict(event="chrony_sample", before=mono - .00002,
                after=mono + .00002, leap="Normal", stratum=3,
                system_offset=.0001, root_delay=.002, root_dispersion=.001,
                frequency_ppm=20, skew_ppm=.1))
        records.append(dict(event="prepared", node=node, config=config,
                            measurement="decoded_frame_delivery"))
        for i in range(60):
            if missing and i == 20:
                continue
            records.append(dict(event="frame", node=node, session_id="s", absolute_frame=i,
                oracle=100 + epoch + i / 30 + skew, error_ms=epoch * 1000,
                measurement="decoded_frame_delivery", dropped=0, sync_age_s=.2))
        records.append(dict(event="complete", total_frames=60))
        records.append(dict(event="probe_complete", returncode=0,
            decoder="v4l2h264dec", binary="/binary", media="media.mp4"))
        path.write_text("\n".join(json.dumps(r) for r in records))

    def pair(self, directory, **kwargs):
        a, b = Path(directory) / "a", Path(directory) / "b"
        self.fixture(a, "a")
        self.fixture(b, "b", epoch=1000, **kwargs)
        return a, b

    def mutate(self, path, callback):
        records = [json.loads(line) for line in path.read_text().splitlines()]
        callback(records)
        path.write_text("\n".join(json.dumps(r) for r in records))

    def test_independent_monotonic_epochs_and_uncertainty(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory, skew=.002)
            result = analyze(paths)
            self.assertTrue(result["passed"], result)
            self.assertAlmostEqual(result["skew_ms"]["maximum"], 2, places=3)
            self.assertGreater(result["upper_bound_ms"]["maximum"], 2)
            self.assertEqual(result["corresponding_frames"], 60)
            self.assertEqual(result["nodes"]["a"]["complete_loops"], 2)
            self.assertAlmostEqual(result["signed_second_minus_first_ms"]["median"], 2, places=3)
            self.assertEqual(result["loop_boundary_samples"], 4)

    def test_independent_system_clock_error_is_included(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory, clock_offset=.002)
            result = analyze(paths)
            self.assertAlmostEqual(result["skew_ms"]["maximum"], 2, places=3)

    def test_definite_failure_and_uncertain_threshold(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory, skew=.060)
            result = analyze(paths)
            self.assertEqual(result["status"], "failed")
            self.assertGreater(result["definitely_over_threshold"], 0)
            paths = self.pair(directory, skew=.028)
            result = analyze(paths)
            self.assertFalse(result["passed"])
            self.assertEqual(result["status"], "inconclusive")
            self.assertEqual(result["observed_over_threshold"], 0)
            self.assertGreater(result["not_proven_under_threshold"], 0)

    def test_missing_frames_fail_coverage(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory, missing=True)
            result = analyze(paths)
            self.assertEqual(result["status"], "failed")
            self.assertEqual(result["nodes"]["b"]["missing_frames"], 1)

    def test_missing_clock_samples_and_clock_step_cannot_pass(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory)
            def remove(records):
                records[:] = [r for r in records if r["event"] != "chrony_sample"]
            self.mutate(paths[1], remove)
            self.assertFalse(analyze(paths)["passed"])
            paths = self.pair(directory)
            def step(records):
                for r in records:
                    if r["event"] == "clock_sample" and r["before"] > 1100.5:
                        r["realtime"] += .01
            self.mutate(paths[1], step)
            result = analyze(paths)
            self.assertFalse(result["passed"])
            self.assertIn("mapping changed", result["errors"][0])

    def test_large_clock_uncertainty_cannot_pass_zero_measured_skew(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory)
            def widen(records):
                for r in records:
                    if r["event"] == "chrony_sample":
                        r["root_dispersion"] = .05
            self.mutate(paths[1], widen)
            result = analyze(paths)
            self.assertEqual(result["skew_ms"]["maximum"], 0)
            self.assertFalse(result["passed"])
            self.assertEqual(result["status"], "inconclusive")

    def test_clock_sample_gap_and_missing_completion(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = self.pair(directory)
            def gap(records):
                clocks = [r for r in records if r["event"] == "clock_sample"]
                records[:] = [r for r in records if r["event"] != "clock_sample"]
                clocks[0]["before"] -= 6
                clocks[0]["after"] -= 6
                clocks[-1]["before"] += 6
                clocks[-1]["after"] += 6
                records.extend((clocks[0], clocks[-1]))
            self.mutate(paths[1], gap)
            result = analyze(paths)
            self.assertFalse(result["passed"])
            self.assertIn("gap exceeds", result["errors"][0])
            paths = self.pair(directory)
            self.mutate(paths[1], lambda rows: rows.__setitem__(slice(None),
                [r for r in rows if r["event"] != "complete"]))
            self.assertFalse(analyze(paths)["passed"])

    def test_invalid_quality_and_frame_identity(self):
        cases = [
            ("chrony_sample", "leap", "Not synchronised"),
            ("chrony_sample", "root_dispersion", float("nan")),
            ("chrony_sample", "root_delay", -1),
            ("chrony_sample", "frequency_ppm", 2000),
            ("frame", "session_id", "wrong"),
            ("prepared", "measurement", "kms_frame_submission"),
            ("probe_complete", "returncode", 1),
        ]
        for event, field, value in cases:
            with self.subTest(event=event, field=field), tempfile.TemporaryDirectory() as directory:
                paths = self.pair(directory)
                def change(records):
                    for r in records:
                        if r["event"] == event:
                            r[field] = value
                self.mutate(paths[1], change)
                self.assertFalse(analyze(paths)["passed"])


if __name__ == "__main__":
    unittest.main()
