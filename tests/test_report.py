import json
from pathlib import Path
import tempfile
import unittest

from dev.simulation.report import analyze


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
