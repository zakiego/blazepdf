# /// script
# requires-python = ">=3.10"
# dependencies = ["rapidfuzz==3.14.7", "pdfminer.six==20260107"]
# ///
"""Tests for the ratchet in reading_order.py: uv run bench/test_reading_order.py"""

from __future__ import annotations

import contextlib
import copy
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import reading_order as ro  # noqa: E402


def result(platform: str = "linux-x86_64") -> dict:
    """A run of all three sections, the way reading_order.py writes it."""
    fam = {
        "invoice": {"pages": 100, "bad_pages": 60, "breaks": 150, "missing": 0, "panics": 0, "fingerprint": "00000000000000aa"},
        "scan-skew": {"pages": 100, "bad_pages": 8, "breaks": 90, "missing": 0, "panics": 0, "fingerprint": "00000000000000bb"},
    }
    return {
        "schema": 1,
        "pages": 100,
        "platform": platform,
        "sections": list(ro.SECTIONS),
        "families": fam,
        "files": {"prose": {"order": 1.0, "content": 1.0}},
        "tagged-geometry": {"p17.pdf": {"pages": 3, "blocks": 30, "bad_pages": 1, "broken": 2, "order_breaks": 1, "repeated": 0}},
        "informational": {"top-to-bottom": {"invoice": {"pages": 100, "bad_pages": 70, "breaks": 200, "missing": 0}, "scan-skew": {"pages": 100, "bad_pages": 100, "breaks": 900, "missing": 0}}},
    }


class Ratchet(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.saved = (ro.ROOT, ro.BASELINE, ro.in_ci)
        # the same results locally and in CI, where check refuses an off-platform run outright
        ro.in_ci = lambda: False
        ro.ROOT = Path(self.tmp.name)
        ro.BASELINE = ro.ROOT / "baseline.json"
        ro.BASELINE.write_text(ro.dump_baseline(ro.baseline_of(result())))

    def tearDown(self):
        ro.ROOT, ro.BASELINE, ro.in_ci = self.saved
        self.tmp.cleanup()

    def base(self) -> dict:
        return json.loads(ro.BASELINE.read_text())

    def run_quiet(self, fn, *args) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = fn(*args)
        return code, out.getvalue()

    def test_baseline_keeps_what_rows_were_measured_on(self):
        row = self.base()["families"]["invoice"]
        self.assertEqual(row["fingerprint"], "00000000000000aa")
        self.assertEqual((row["raster_bad_pages"], row["raster_breaks"]), (70, 200))

    def test_unchanged_run_passes(self):
        self.assertEqual(self.run_quiet(ro.check, self.base(), result())[0], 0)

    def test_relabel_that_looks_like_an_improvement_fails_check(self):
        r = result()
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=40)
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS invoice fingerprint", out)

    def test_update_refuses_a_relabel_not_named(self):
        r = result()
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=40)
        before = ro.BASELINE.read_text()
        for accept in (set(), {"invoice"}):
            code, out = self.run_quiet(ro.update, self.base(), r, accept, set())
            self.assertEqual(code, 1, out)
            self.assertEqual(ro.BASELINE.read_text(), before)

    def test_update_takes_a_named_relabel(self):
        r = result()
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=80)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["families"]["invoice"]["fingerprint"], "00000000000000cc")
        self.assertEqual(self.base()["families"]["invoice"]["bad_pages"], 80)

    def test_scorer_change_shows_in_the_top_to_bottom_numbers(self):
        r = result()
        r["informational"]["top-to-bottom"]["invoice"]["breaks"] = 180
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS invoice raster_breaks", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})[0], 0)

    def test_relabel_of_an_unchanged_row_is_refused(self):
        code, out = self.run_quiet(ro.update, self.base(), result(), set(), {"invoice"})
        self.assertEqual(code, 1, out)

    def test_run_without_fingerprints_is_refused(self):
        r = result()
        del r["families"]["invoice"]["fingerprint"]
        del r["informational"]["top-to-bottom"]
        self.assertEqual(self.run_quiet(ro.check, self.base(), r)[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)

    def test_platform_row_fingerprint_is_enforced_off_platform(self):
        r = result("macos-aarch64")
        r["families"]["scan-skew"]["fingerprint"] = "00000000000000dd"
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS scan-skew fingerprint", out)

    def test_off_platform_relabel_of_the_platform_row_needs_equal_counts(self):
        r = result("macos-aarch64")
        r["families"]["scan-skew"]["fingerprint"] = "00000000000000dd"
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        r["families"]["scan-skew"]["breaks"] = 91
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, {"scan-skew"}, {"scan-skew"})[0], 1)
        r["families"]["scan-skew"]["breaks"] = 90
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"scan-skew"})
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["platform"], "linux-x86_64")
        self.assertEqual(self.base()["families"]["scan-skew"]["fingerprint"], "00000000000000dd")

    def test_off_platform_count_change_of_the_platform_row_only_warns_in_check(self):
        r = result("macos-aarch64")
        r["families"]["scan-skew"]["breaks"] = 91
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 0, out)
        self.assertIn("warning: scan-skew breaks", out)

    def test_off_platform_adds_a_missing_fingerprint_with_a_warning(self):
        base = self.base()
        for row in base["families"].values():
            for m in ro.LABEL_METRICS:
                row.pop(m)
        ro.BASELINE.write_text(ro.dump_baseline(base))
        code, out = self.run_quiet(ro.update, copy.deepcopy(base), result("macos-aarch64"), set(), set())
        self.assertEqual(code, 0, out)
        self.assertIn("warning", out)
        self.assertEqual(self.base()["platform"], "linux-x86_64")
        self.assertEqual(self.base()["families"]["scan-skew"]["fingerprint"], "00000000000000bb")


if __name__ == "__main__":
    unittest.main()
