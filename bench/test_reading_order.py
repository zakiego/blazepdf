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
import block_score as ro_score  # noqa: E402
import tagged_truth as ro_truth  # noqa: E402


def result(platform: str = "linux-x86_64") -> dict:
    """A run of all three sections, the way reading_order.py writes it."""
    fam = {
        "invoice": {"pages": 100, "bad_pages": 60, "breaks": 150, "missing": 0, "panics": 0, "fingerprint": "00000000000000aa", "clusters": {"a": {"pages": 50, "bad_pages": 40}, "b": {"pages": 50, "bad_pages": 20}}},
        "scan-skew": {"pages": 100, "bad_pages": 8, "breaks": 90, "missing": 0, "panics": 0, "fingerprint": "00000000000000bb"},
    }
    return {
        "schema": 1,
        "pages": 100,
        "platform": platform,
        "sections": list(ro.SECTIONS),
        "library": "1111111111111111",
        "scorers": {"families": "000000000000f001", "tagged": "000000000000f002"},
        "families": fam,
        "files": {"prose": {"order": 1.0, "content": 1.0}},
        "tagged-geometry": {"p17.pdf": {"pages": 3, "blocks": 30, "bad_pages": 1, "broken": 2, "order_breaks": 1, "repeated": 0, "reversed_bad_pages": 3, "reversed_order_breaks": 27, "truth": "00000000000000d1"}},
        "tagged-auto": {"p17.pdf": {"pages": 3, "blocks": 30, "bad_pages": 0, "broken": 0, "order_breaks": 0, "repeated": 0, "reversed_bad_pages": 3, "reversed_order_breaks": 27, "truth": "00000000000000d1"}},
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
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=40)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["families"]["invoice"]["fingerprint"], "00000000000000cc")
        self.assertEqual(self.base()["families"]["invoice"]["bad_pages"], 40)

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

    def test_off_platform_adding_a_fingerprint_is_a_relabel(self):
        base = self.base()
        for row in base["families"].values():
            for m in ro.LABEL_METRICS:
                row.pop(m, None)
        ro.BASELINE.write_text(ro.dump_baseline(base))
        r = result("macos-aarch64")
        self.assertEqual(self.run_quiet(ro.update, copy.deepcopy(base), r, set(), set())[0], 1)
        code, out = self.run_quiet(ro.update, copy.deepcopy(base), r, set(), {"invoice", "scan-skew"})
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["platform"], "linux-x86_64")
        self.assertEqual(self.base()["families"]["scan-skew"]["fingerprint"], "00000000000000bb")

    # review-1-3 finding 1: a scorer change that moves a row whose probe numbers don't move

    def test_family_scorer_change_that_moves_a_row_is_a_relabel(self):
        r = result()
        r["scorers"]["families"] = "000000000000f00a"
        r["families"]["invoice"]["bad_pages"] = 50
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS invoice scorer", out)
        self.assertNotIn("LABELS scan-skew", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})[0], 0)
        self.assertEqual(self.base()["scorers"]["families"], "000000000000f00a")

    def test_family_scorer_change_with_no_row_moved_needs_only_an_update(self):
        r = result()
        r["scorers"]["families"] = "000000000000f00a"
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("SCORER families", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 0)
        self.assertEqual(self.run_quiet(ro.check, self.base(), r)[0], 0)

    # finding 2: the tagged rows

    def test_tagged_scorer_change_that_moves_a_row_is_a_relabel(self):
        r = result()
        r["scorers"]["tagged"] = "000000000000f00b"
        r["tagged-geometry"]["p17.pdf"]["order_breaks"] = 0
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS tagged-geometry:p17.pdf scorer", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"tagged-geometry:p17.pdf"})[0], 0)

    def test_tagged_auto_rows_round_trip(self):
        base = self.base()
        self.assertEqual(base["tagged-auto"], result()["tagged-auto"])
        self.assertEqual(json.loads(ro.dump_baseline(base)), base)
        self.assertIn("tagged-auto:p17.pdf", ro.rows(base))
        self.assertEqual(self.run_quiet(ro.check, base, result())[0], 0)

    def test_tagged_auto_row_that_gets_worse_fails(self):
        r = result()
        r["tagged-auto"]["p17.pdf"]["bad_pages"] = 1
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("WORSE tagged-auto:p17.pdf bad_pages 0 -> 1", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, {"tagged-auto:p17.pdf"}, set())[0], 0)

    def test_tagged_scorer_change_that_moves_a_tagged_auto_row_is_a_relabel(self):
        r = result()
        r["scorers"]["tagged"] = "000000000000f00b"
        r["tagged-auto"]["p17.pdf"]["broken"] = 1
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS tagged-auto:p17.pdf scorer", out)
        self.assertNotIn("LABELS tagged-geometry:p17.pdf", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)
        # 0 -> 1 broken is also worse: a relabel doesn't excuse it
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"tagged-auto:p17.pdf"})[0], 1)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, {"tagged-auto:p17.pdf"}, {"tagged-auto:p17.pdf"})[0], 0)

    def test_new_tagged_auto_rows_are_extra(self):
        base = self.base()
        del base["tagged-auto"]
        ro.BASELINE.write_text(ro.dump_baseline(base))
        code, out = self.run_quiet(ro.check, base, result())
        self.assertEqual(code, 1)
        self.assertIn("EXTRA tagged-auto:p17.pdf", out)
        self.assertEqual(self.run_quiet(ro.update, base, result(), set(), set())[0], 0)
        self.assertEqual(self.run_quiet(ro.check, self.base(), result())[0], 0)

    def test_tagged_probe_numbers_are_labels(self):
        r = result()
        r["tagged-geometry"]["p17.pdf"].update(reversed_order_breaks=20, order_breaks=0)
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS tagged-geometry:p17.pdf reversed_order_breaks", out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 1)

    def test_tagged_scorer_hash_covers_block_score(self):
        self.assertEqual(ro.tagged_scorer_hash(), ro.tree_hash([ro.BLOCK_SCORE, ro.ROWS_SRC]))
        self.assertEqual(len(ro.tagged_scorer_hash()), 16)

    def test_reversed_reader_breaks_every_pair(self):
        pages = [{"blocks": ["alpha block one here", "beta block two here", "gamma block three here"]}]
        got = ro.file_score(pages, ro.reversed_texts(pages))
        self.assertEqual((got["bad_pages"], got["broken"], got["order_breaks"]), (1, 0, 2))

    # finding 3: a relabel never lets a row get worse unnamed, and needs the baseline's library

    def test_relabel_does_not_excuse_a_worse_row(self):
        r = result()
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=90)
        before = ro.BASELINE.read_text()
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})
        self.assertEqual(code, 1, out)
        self.assertIn("WORSE invoice bad_pages", out)
        self.assertEqual(ro.BASELINE.read_text(), before)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, {"invoice"}, {"invoice"})[0], 0)

    def test_relabel_needs_the_baselines_library(self):
        r = result()
        r["library"] = "2222222222222222"
        r["families"]["invoice"].update(fingerprint="00000000000000cc", bad_pages=40)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice"})
        self.assertEqual(code, 1, out)
        self.assertIn("library", out)

    # a library change that moves the pages' fingerprint (a new input written into every page), no count moved

    def library_and_fingerprints_moved(self) -> dict:
        r = result()
        r["library"] = "2222222222222222"
        r["families"]["invoice"]["fingerprint"] = "00000000000000cc"
        r["families"]["scan-skew"]["fingerprint"] = "00000000000000dd"
        return r

    def test_fingerprints_moving_with_the_library_need_both_flags(self):
        r = self.library_and_fingerprints_moved()
        both = {"invoice", "scan-skew"}
        for rel, lib in ((set(), False), (both, False), (set(), True)):
            code, out = self.run_quiet(ro.update, self.base(), r, set(), rel, lib)
            self.assertEqual(code, 1, out)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), both, True)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["library"], "2222222222222222")
        self.assertEqual(self.base()["families"]["invoice"]["fingerprint"], "00000000000000cc")

    def test_library_changed_refuses_a_relabeled_row_whose_count_moved(self):
        r = self.library_and_fingerprints_moved()
        r["families"]["invoice"]["bad_pages"] = 40
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice", "scan-skew"}, True)
        self.assertEqual(code, 1, out)
        self.assertIn("invoice", out)

    def test_library_changed_needs_a_changed_library(self):
        r = result()
        r["families"]["invoice"]["fingerprint"] = "00000000000000cc"
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"invoice"}, True)
        self.assertEqual(code, 1, out)

    def test_library_changed_lets_rows_not_relabeled_get_better(self):
        r = self.library_and_fingerprints_moved()
        r["families"]["scan-skew"]["fingerprint"] = "00000000000000bb"
        r["families"]["scan-skew"]["bad_pages"] = 4
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"invoice"}, True)[0], 0)
        self.assertEqual(self.base()["families"]["scan-skew"]["bad_pages"], 4)

    def test_layout_change_updates_the_library(self):
        r = result()
        r["library"] = "2222222222222222"
        r["families"]["invoice"]["bad_pages"] = 40
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), set())[0], 0)
        self.assertEqual(self.base()["library"], "2222222222222222")

    def test_run_losing_a_label_metric_is_refused_whatever_the_flags(self):
        r = result()
        del r["families"]["invoice"]["fingerprint"]
        for accept, rel in ((set(), set()), ({"invoice"}, set()), ({"invoice"}, {"invoice"})):
            code, out = self.run_quiet(ro.update, self.base(), r, accept, rel)
            self.assertEqual(code, 1, out)
        self.assertIn("LOST invoice fingerprint", out)

    def test_tagged_row_keeps_its_truth_digest(self):
        self.assertEqual(self.base()["tagged-geometry"]["p17.pdf"]["truth"], "00000000000000d1")

    def test_truth_put_in_another_order_needs_relabel(self):
        # the same blocks in prasasti's order: the reversed reader can't see it, the digest does
        r = result()
        r["tagged-geometry"]["p17.pdf"].update(truth="00000000000000d2", order_breaks=0, bad_pages=0)
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)
        self.assertIn("LABELS tagged-geometry:p17.pdf truth", out)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), set())
        self.assertEqual(code, 1, out)
        self.assertEqual(self.run_quiet(ro.update, self.base(), r, set(), {"tagged-geometry:p17.pdf"})[0], 0)
        self.assertEqual(self.base()["tagged-geometry"]["p17.pdf"]["truth"], "00000000000000d2")

    def test_truth_change_is_refused_with_a_changed_library(self):
        r = result()
        r["library"] = "2222222222222222"
        r["tagged-geometry"]["p17.pdf"].update(truth="00000000000000d2", order_breaks=0)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), {"tagged-geometry:p17.pdf"})
        self.assertEqual(code, 1, out)

    # the baseline against the base branch's: what a review reads, however the file was written

    def test_baseline_diff_lists_worse_relabeled_and_gone_rows(self):
        old = self.base()
        r = result()
        r["library"] = "2222222222222222"
        r["families"]["invoice"]["bad_pages"] = 90
        r["families"]["scan-skew"].update(fingerprint="00000000000000cc", bad_pages=4)
        del r["files"]["prose"]
        lines = ro.baseline_diff(old, ro.baseline_of(r))
        text = "\n".join(lines)
        self.assertIn("WORSE invoice bad_pages 60 -> 90", text)
        self.assertIn("LABELS scan-skew fingerprint", text)
        self.assertIn("MISSING files:prose", text)
        self.assertIn("LIBRARY 1111111111111111 -> 2222222222222222", text)

    def test_baseline_diff_of_the_same_baseline_is_empty(self):
        self.assertEqual(ro.baseline_diff(self.base(), self.base()), [])

    def test_init_refuses_when_git_has_the_baseline(self):
        saved = ro.baseline_in_git
        ro.baseline_in_git = lambda: True
        try:
            ro.BASELINE.unlink()
            code, out = self.run_quiet(ro.init, result())
            self.assertEqual(code, 1, out)
            self.assertFalse(ro.BASELINE.exists())
            ro.baseline_in_git = lambda: False
            self.assertEqual(self.run_quiet(ro.init, result())[0], 0)
        finally:
            ro.baseline_in_git = saved

    # per-cluster counts: a family total that hides a cluster that got worse

    def cluster_traded(self) -> dict:
        r = result()
        inv = r["families"]["invoice"]
        inv["clusters"]["a"]["bad_pages"] = 10
        inv["clusters"]["b"]["bad_pages"] = 30
        inv.update(bad_pages=40, breaks=130)
        return r

    def test_baseline_keeps_per_cluster_counts(self):
        self.assertEqual(self.base()["clusters"]["invoice"], {"a": [50, 40], "b": [50, 20]})

    def test_worse_cluster_is_reported_without_failing_the_update(self):
        r = self.cluster_traded()
        code, out = self.run_quiet(ro.check, self.base(), r)
        self.assertEqual(code, 1)  # the family is BETTER, which needs --update
        self.assertIn("WORSE-CLUSTER invoice [b] bad_pages 20 -> 30", out)
        self.assertNotIn("[a]", out)
        code, out = self.run_quiet(ro.update, self.base(), r, set(), set())
        self.assertEqual(code, 0, out)
        self.assertIn("WORSE-CLUSTER invoice [b]", out)
        self.assertEqual(self.base()["clusters"]["invoice"]["b"], [50, 30])

    def test_cluster_within_one_percent_is_quiet(self):
        r = result()
        r["families"]["invoice"]["clusters"]["b"]["bad_pages"] = 20
        r["families"]["invoice"]["clusters"]["a"]["bad_pages"] = 40
        # 50 pages: a rise of 1 page is 2%, so take a 200-page cluster for the 1% edge
        base = self.base()
        base["clusters"]["invoice"]["a"] = [200, 40]
        r["families"]["invoice"]["clusters"]["a"] = {"pages": 200, "bad_pages": 42}
        _, out = self.run_quiet(ro.check, base, r)
        self.assertNotIn("WORSE-CLUSTER", out)
        r["families"]["invoice"]["clusters"]["a"]["bad_pages"] = 43
        _, out = self.run_quiet(ro.check, base, r)
        self.assertIn("WORSE-CLUSTER invoice [a]", out)

    def test_relabeled_family_has_no_cluster_report(self):
        r = self.cluster_traded()
        r["families"]["invoice"]["fingerprint"] = "00000000000000cc"
        _, out = self.run_quiet(ro.check, self.base(), r)
        self.assertNotIn("WORSE-CLUSTER", out)

    def test_worse_cluster_is_in_the_baseline_diff(self):
        old = self.base()
        self.run_quiet(ro.update, old, self.cluster_traded(), set(), set())
        self.assertIn("WORSE-CLUSTER invoice [b] bad_pages 20 -> 30", "\n".join(ro.baseline_diff(old, self.base())))

    def test_run_without_library_or_scorers_is_refused(self):
        for key in ("library", "scorers"):
            r = result()
            del r[key]
            code, out = self.run_quiet(ro.update, self.base(), r, set(), set())
            self.assertEqual(code, 1, out)
            self.assertIn("doesn't say", out)


class DrawnTruth(unittest.TestCase):
    """inside="drawn": the tag blocks, their sequences in the order the page draws them."""

    # (mcid, block) in tree order; texts in the order the page draws them
    LEAVES = [(0, 1), (3, 2), (1, 2), (2, 2), (4, 3), (5, 3)]
    TEXTS = {0: "Title", 1: "Managing ", 2: "Resources, ", 3: "https://x.pdf", 4: "Second ", 5: "block"}

    def test_tags_join_a_block_in_tree_order(self):
        got = ro.page_blocks(self.LEAVES, self.TEXTS, "tags")
        self.assertEqual(got, ["Title", "https://x.pdfManaging Resources, ", "Second block"])

    def test_drawn_reorders_a_block_drawn_out_of_tag_order(self):
        got = ro.page_blocks(self.LEAVES, self.TEXTS, "drawn")
        self.assertEqual(got, ["Title", "Managing Resources, https://x.pdf", "Second block"])

    def test_drawn_leaves_a_block_in_drawing_order_alone(self):
        leaves = [(0, 1), (1, 2), (2, 2), (3, 2)]
        texts = {0: "Title", 1: "one ", 2: "two ", 3: "three"}
        self.assertEqual(ro.page_blocks(leaves, texts, "drawn"), ro.page_blocks(leaves, texts, "tags"))
        self.assertEqual(ro.page_blocks(leaves, texts, "drawn"), ["Title", "one two three"])

    def test_tagged_rows_name_their_truth(self):
        self.assertEqual(ro.TAGGED["p17.pdf"][1], "tags")
        self.assertEqual(ro.TAGGED["NIST.SP.800-63-3.pdf"][1], "drawn")


class FormsInTags(unittest.TestCase):
    """A form painted inside an MCID belongs to it, its own MCIDs aside (review-2-1 finding 9)."""

    def device(self):
        from pdfminer.pdfinterp import PDFResourceManager
        from pdfminer.psparser import LIT

        d = ro_truth.McidText(PDFResourceManager())
        return d, LIT

    def test_mcid_inside_an_owned_form_is_ignored(self):
        d, lit = self.device()
        d.begin_tag(lit("P"), {"MCID": 0})
        d.begin_figure("Fm1", (0, 0, 1, 1), (1, 0, 0, 1, 0, 0))
        d.begin_tag(lit("Span"), {"MCID": 1})
        self.assertEqual(d._current(), 0)
        d.begin_tag(lit("Artifact"))
        self.assertEqual(d._current(), "artifact")
        d.end_tag()
        d.end_tag()
        d.end_figure("Fm1")
        d.end_tag()
        # a form painted outside any MCID keeps its own
        d.begin_figure("Fm2", (0, 0, 1, 1), (1, 0, 0, 1, 0, 0))
        d.begin_tag(lit("Span"), {"MCID": 3})
        self.assertEqual(d._current(), 3)


class LineShape(unittest.TestCase):
    """Lines of 1 or 2 characters and marks with no letter before them (review-2-1 finding 3)."""

    def test_short_lines(self):
        pages = ["Memorized secrets\nM\ne\nri\n  z \n\nabc", "x\n"]
        self.assertEqual(ro.line_shape(pages)["short_lines"], 5)

    def test_a_word_cut_into_lines_counts_and_the_word_does_not(self):
        whole = ro.line_shape(["Memorized secrets"])
        cut = ro.line_shape(["M\ne\nm\no\nri\nz\ned\n sec\nret\ns"])
        self.assertEqual(whole["short_lines"], 0)
        self.assertEqual(cut["short_lines"], 8)

    def test_detached_marks(self):
        # U+0302 after a letter is attached; at the start of a page, a line or after a space it isn't
        pages = ["ŵ ẑ", "̂x", "a ̂ ̂\nb\n̂"]
        self.assertEqual(ro.line_shape(pages)["detached_marks"], 4)

    def test_rows_are_lower_is_better(self):
        self.assertLessEqual(set(ro.LINE_SHAPE), ro.LOWER_IS_BETTER)
        self.assertLessEqual(set(ro.LINE_SHAPE), set(ro.TAGGED_METRICS))

    def test_shape_only_rows_are_ratcheted(self):
        r = result()
        for section in ro.TAGGED_SECTIONS:
            r[section]["p17.pdf"].update(short_lines=10, detached_marks=2)
            r[section]["PDF32000_2008.pdf"] = {"short_lines": 865, "detached_marks": 0}
        base = ro.baseline_of(r)
        self.assertEqual(base["tagged-auto"]["PDF32000_2008.pdf"], {"short_lines": 865, "detached_marks": 0})
        worse = copy.deepcopy(r)
        worse["tagged-auto"]["PDF32000_2008.pdf"]["short_lines"] = 3226
        worse["tagged-geometry"]["p17.pdf"]["detached_marks"] = 3
        d = ro.compare(base, ro.baseline_of(worse))
        self.assertIn("WORSE tagged-auto:PDF32000_2008.pdf short_lines 865 -> 3226", d.worse)
        self.assertIn("WORSE tagged-geometry:p17.pdf detached_marks 2 -> 3", d.worse)
        better = copy.deepcopy(r)
        better["tagged-auto"]["p17.pdf"]["short_lines"] = 9
        self.assertEqual(ro.compare(base, ro.baseline_of(better)).better, ["BETTER tagged-auto:p17.pdf short_lines 10 -> 9: run --update and commit"])

    def test_pdf32000_is_a_shape_only_row(self):
        self.assertIn("PDF32000_2008.pdf", ro.SHAPE_ONLY)
        self.assertNotIn("PDF32000_2008.pdf", ro.TAGGED)


class TornRows(unittest.TestCase):
    """Printed rows torn apart, judged by the tags (review-2-2 findings 1 and 5, review-2-3 finding 3)."""

    # an algorithm step and its comment, and a row of two prose columns
    PRINTED = "17: ê ← NTT(e)          ▷ run NTT k times\n" "Left column line one     Right column line one\n" "1     x\n"
    # the tags read the step with its comment, and the columns one after the other
    TAGS = "17: e ← NTT(e) ▷ run NTT k times\nLeft column line one\nLeft column line two\nRight column line one"

    def test_pairs_of_a_printed_line(self):
        self.assertEqual(ro.row_pairs(self.PRINTED), ["17entte" + "runnttktimes", "leftcolumnlineone" + "rightcolumnlineone"])

    def test_a_statement_torn_from_its_comment_counts(self):
        kept = "17: e ← NTT(e)̂ ▷ run NTT k times\nLeft column line one\nLeft column line two\nRight column line one"
        torn = "17: e ← ̂ NTT(e)\n18: x\n▷ run NTT k times\nLeft column line one\nLeft column line two\nRight column line one"
        self.assertEqual(ro.torn_rows(self.PRINTED, kept, self.TAGS), 0)
        self.assertEqual(ro.torn_rows(self.PRINTED, torn, self.TAGS), 1)

    def test_columns_the_tags_read_apart_are_not_torn(self):
        # geometry glues the two columns; that keeps the printed row, but the tags never read it as one run
        glued = "17: e ← NTT(e) ▷ run NTT k times\nLeft column line one Right column line one\nLeft column line two"
        self.assertEqual(ro.torn_rows(self.PRINTED, glued, self.TAGS), 0)
        self.assertEqual(ro.torn_rows(self.PRINTED, self.TAGS, self.TAGS), 0)

    def test_a_row_on_two_output_lines_next_to_each_other_is_not_torn(self):
        # white space is not scored: only a pair with other text between its halves is torn
        row = "Left column line one     Right column line one"
        self.assertEqual(ro.torn_rows(row, "Left column line one\nRight column line one", row), 0)

    def test_no_reference_tears_nothing(self):
        self.assertEqual(ro.page_measures("x", self.PRINTED)[3], 0)
        self.assertEqual(ro.page_measures("x", self.PRINTED, reference=self.TAGS)[3], 1)
        # with a truth, the reference is its blocks joined in their order
        self.assertEqual(ro.page_measures("x", self.PRINTED, ["17: e ← NTT(e)", "▷ run NTT k times"])[3], 1)

    def test_an_accent_is_not_part_of_the_line(self):
        # NFKC would compose e and U+0302 into one letter and miss the row
        self.assertEqual(ro.bare("ê"), "e")
        self.assertEqual(ro.bare("\U0001d41e"), "e")

    def test_worse_pages_go_by_block_errors_first(self):
        geometry = [(1, 0, 0, 0), (0, 2, 0, 0), (0, 0, 0, 3), (5, 0, 0, 0)]
        auto = [(0, 9, 9, 9), (0, 2, 1, 0), (0, 0, 0, 4), (6, 0, 0, 0)]
        self.assertEqual(ro.worse_pages(geometry, auto), [2, 3, 4])
        self.assertEqual(ro.worse_pages(geometry, geometry), [])

    def test_torn_rows_ratchet_and_worse_pages_do_not(self):
        self.assertIn("torn_rows", ro.LOWER_IS_BETTER)
        self.assertIn("torn_rows", ro.TAGGED_METRICS)
        self.assertNotIn("worse_pages", ro.LOWER_IS_BETTER)
        self.assertNotIn("worse_pages", ro.TAGGED_METRICS)

    def test_rows_source_is_part_of_the_tagged_scorer(self):
        self.assertTrue(ro.ROWS_SRC.exists())
        saved = ro.ROWS_SRC
        try:
            ro.ROWS_SRC = ro.BLOCK_SCORE
            other = ro.tagged_scorer_hash()
        finally:
            ro.ROWS_SRC = saved
        self.assertNotEqual(ro.tagged_scorer_hash(), other)


class TableRows(unittest.TestCase):
    """A tagged table row scored as one block: its cells cell by cell, or line by line across the cells."""

    # one row of two cells of two lines each, and a second row of one line
    ROW = "Name of the taxpayer" + "Street address and city"
    CELLS = ["Name of the taxpayer", "Street address and city"]
    NEXT = "Second row first cell and its neighbour"
    BLOCKS = ["Heading of the table", ROW, NEXT]
    ROWS = [None, CELLS, ["Second row first cell", "and its neighbour"]]

    def score(self, text: str) -> tuple:
        return ro_score.page_score(self.BLOCKS, text, "", self.ROWS)

    def test_row_read_cell_by_cell_is_whole(self):
        text = "Heading of the table\nName of the\ntaxpayer\nStreet address\nand city\nSecond row first cell and its neighbour"
        self.assertEqual(self.score(text), (3, 0, 0, 0))

    def test_row_read_line_by_line_with_one_line_cells_is_whole(self):
        # a label of one line beside a value of two, read on the line it sits on
        blocks = ["Heading of the table", self.ROW, "Label" + "First line of the value second line"]
        rows = [None, self.CELLS, ["Label", "First line of the value second line"]]
        text = "Heading of the table\nName of the taxpayer Street address and city\nFirst line of the value\nLabel\nsecond line"
        self.assertEqual(ro_score.page_score(blocks, text, "", rows), (3, 0, 0, 0))

    def test_cells_of_several_lines_read_across_each_other_are_broken(self):
        # review-3-1 finding 4: the letters of the row are all in one stretch, but no cell is one run
        text = "Heading of the table\nName of the Street address\ntaxpayer and city\nSecond row first cell and its neighbour"
        self.assertEqual(self.score(text), (3, 1, 0, 0))
        self.assertEqual(ro_score.torn_cells(self.BLOCKS, text, "", self.ROWS), 2)
        # without the row the same block is broken, as before
        self.assertEqual(ro_score.page_score(self.BLOCKS, text, "")[1], 1)

    def test_interleaved_table_cells_of_63b_page_22_are_broken(self):
        cells = ["Permitted Authenticator Types", "SF OTP Device plus Software;", "MF OTP Device; SF Crypto Device or Software;"]
        blocks = ["".join(cells)]
        text = "Permitted MF OTP Device; SF OTP Device plus\nAuthenticator SF Crypto Device or\nTypes Software; Software;"
        self.assertEqual(ro_score.page_score(blocks, text, "", [cells])[1], 1)
        self.assertEqual(ro_score.torn_cells(blocks, text, "", [cells]), 3)
        whole = "Permitted Authenticator Types\nSF OTP Device plus\nSoftware;\nMF OTP Device; SF Crypto Device or\nSoftware;"
        self.assertEqual(ro_score.page_score(blocks, whole, "", [cells])[1], 0)
        self.assertEqual(ro_score.torn_cells(blocks, whole, "", [cells]), 0)

    def test_a_centred_cell_read_on_its_printed_line_is_whole(self):
        # p17 page 19: "3 years." sits beside the second of three lines and is read there
        cells = ["1", "File a return and (2), (3), and (4) don't apply to you,", "3 years."]
        blocks = ["".join(cells)]
        text = "1 File a return and (2),\n(3), and 3 years.\n(4) don't apply to you,"
        self.assertEqual(ro_score.page_score(blocks, text, "", [cells]), (1, 0, 0, 0))
        self.assertEqual(ro_score.torn_cells(blocks, text, "", [cells]), 0)

    def test_a_short_cell_whose_letters_occur_in_its_neighbour_is_taken_out(self):
        # review-3-2 finding 6, NIST SP 800-63-3 p. 38: "N/A" squashes to "na", also in "uNAuthorized"
        cells = ["Unauthorized release of sensitive information", "N/A", "Low/Mod", "High"]
        blocks = ["".join(cells)]
        text = "Unauthorized release of sensitive N/A Low/Mod High\ninformation"
        self.assertEqual(ro_score.page_score(blocks, text, "", [cells]), (1, 0, 0, 0))
        self.assertEqual(ro_score.torn_cells(blocks, text, "", [cells]), 0)
        # cells of several lines read across each other stay broken with such a cell beside them
        cells = ["Name of the taxpayer", "Street address and city", "N/A"]
        text = "Name of the Street address N/A\ntaxpayer and city"
        self.assertEqual(ro_score.page_score(["".join(cells)], text, "", [cells])[1], 1)

    def test_a_row_cut_into_columns_tears_no_cell(self):
        text = "Heading of the table\nName of the\ntaxpayer\nSecond row first cell\nStreet address\nand city\nand its neighbour"
        self.assertEqual(ro_score.torn_cells(self.BLOCKS, text, "", self.ROWS), 0)

    def test_file_score_counts_torn_cells(self):
        text = "Heading of the table\nName of the Street address\ntaxpayer and city\nSecond row first cell and its neighbour"
        self.assertEqual(ro.file_score([{"blocks": self.BLOCKS, "rows": self.ROWS}], [text])["torn_cells"], 2)

    def test_a_page_newly_broken_behind_a_better_total_is_reported(self):
        def b(pages, truth="aa"):
            return {"scorers": {"tagged": "s"}, "tagged-geometry": {"fw9.pdf": {"broken": 1, "truth": truth}}, "page-errors": {"tagged-geometry:fw9.pdf": pages}}

        old, new = b({"1": 4, "5": 10}), b({"1": 11, "5": 1})
        self.assertEqual(ro.page_report(old, new), ["WORSE-PAGES tagged-geometry:fw9.pdf 1 pages: 1 (4 -> 11) (block errors; a report, not enforced)"])
        self.assertEqual(ro.page_report(old, b({"1": 4, "5": 10, "6": 2})), ["WORSE-PAGES tagged-geometry:fw9.pdf 1 pages: 6 (0 -> 2) (block errors; a report, not enforced)"])
        # another truth or another scorer: the pages aren't comparable
        self.assertEqual(ro.page_report(old, b({"1": 11}, truth="bb")), [])
        self.assertEqual(ro.page_report(old, {**new, "scorers": {"tagged": "t"}}), [])
        self.assertEqual(ro.baseline_diff(old | {"platform": "p", "pages": 1}, new | {"platform": "p", "pages": 1})[-1], "WORSE-PAGES tagged-geometry:fw9.pdf 1 pages: 1 (4 -> 11)")

    def test_torn_cells_ratchet(self):
        self.assertIn("torn_cells", ro.TAGGED_METRICS)
        self.assertIn("torn_cells", ro.LOWER_IS_BETTER)

    def test_table_cut_into_columns_breaks_every_row(self):
        text = "Heading of the table\nName of the\ntaxpayer\nSecond row first cell\nStreet address\nand city\nand its neighbour"
        self.assertEqual(self.score(text)[1], 2)

    def test_two_rows_swapped_is_one_order_break(self):
        text = "Second row first cell and its neighbour\nStreet address\nName of the taxpayer\nand city"
        self.assertEqual(ro_score.page_score(self.BLOCKS[1:], text, "", self.ROWS[1:]), (2, 0, 1, 0))

    def test_row_with_a_foreign_word_inside_is_broken(self):
        text = "Heading of the table\nStreet address\nfootnote\nName of the taxpayer\nand city\nSecond row first cell and its neighbour"
        self.assertEqual(self.score(text)[1], 1)

    def test_order_of_the_cells_inside_a_row_is_not_checked(self):
        # a label set in the middle of its row's height is read on the line it sits on
        text = "Heading of the table\nStreet address\nName of the taxpayer\nand city\nSecond row first cell and its neighbour"
        self.assertEqual(self.score(text), (3, 0, 0, 0))

    def test_file_score_reads_the_rows_of_a_page(self):
        text = "Heading of the table\nStreet address\nName of the taxpayer\nand city\nSecond row first cell and its neighbour"
        page = {"blocks": self.BLOCKS, "rows": self.ROWS}
        self.assertEqual(ro.file_score([page], [text])["broken"], 0)
        self.assertEqual(ro.file_score([{"blocks": self.BLOCKS}], [text])["broken"], 1)

    def test_truth_keeps_the_cells_of_a_row(self):
        # (mcid, block, cell): block 2 is a row of two cells, the first in two sequences
        leaves = [(0, 1, None), (1, 2, 1), (2, 2, 1), (3, 2, 2), (4, 3, None)]
        texts = {0: "Title", 1: "Name of ", 2: "the taxpayer", 3: "Street", 4: "After"}
        blocks, rows = ro_truth.page_rows(leaves, texts, "tags", {2})
        self.assertEqual(blocks, ["Title", "Name of the taxpayerStreet", "After"])
        self.assertEqual(rows, [None, ["Name of the taxpayer", "Street"], None])
        self.assertEqual(ro.page_blocks([(m, b) for m, b, _ in leaves], texts, "tags"), blocks)

    def test_walker_makes_a_row_one_block(self):
        from pdfminer.psparser import LIT

        def el(role, kids):
            return {"S": LIT(role), "K": kids}

        tree = el("Table", [el("TR", [el("TH", [0]), el("TD", [el("P", [1]), el("P", [2])])]), el("TR", [el("TD", [3])])])
        w = ro_truth.Walker({}, {})
        w.walk(tree, 0, None, None)
        # (page, mcid, block, cell) in tree order
        self.assertEqual([m for _, m, _, _ in w.out], [0, 1, 2, 3])
        blocks = [b for _, _, b, _ in w.out]
        cells = [c for _, _, _, c in w.out]
        self.assertEqual(blocks[0], blocks[2])
        self.assertNotEqual(blocks[2], blocks[3])
        self.assertEqual(w.rows, set(blocks))
        self.assertEqual(cells[1], cells[2])
        self.assertEqual(len({cells[0], cells[1], cells[3]}), 3)


class Rescored(unittest.TestCase):
    """A changed scorer that drops or adds a number of its rows is a relabel, not a shape change."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.saved = (ro.ROOT, ro.BASELINE, ro.in_ci)
        ro.in_ci = lambda: False
        ro.ROOT = Path(self.tmp.name)
        ro.BASELINE = ro.ROOT / "baseline.json"
        old = result()
        old["tagged-auto"]["p17.pdf"]["worse_pages"] = 5
        ro.BASELINE.write_text(ro.dump_baseline(ro.baseline_of(old) | {"tagged-auto": {"p17.pdf": {**old["tagged-auto"]["p17.pdf"]}}}))

    def tearDown(self):
        ro.ROOT, ro.BASELINE, ro.in_ci = self.saved
        self.tmp.cleanup()

    def quiet(self, fn, *args) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = fn(*args)
        return code, out.getvalue()

    def base(self) -> dict:
        return json.loads(ro.BASELINE.read_text())

    def test_same_scorer_dropping_a_number_is_missing(self):
        d = ro.compare(self.base(), ro.baseline_of(result()))
        self.assertIn("MISSING tagged-auto:p17.pdf worse_pages: in the baseline, not in this run", d.shape)

    def test_new_scorer_dropping_a_number_needs_relabel(self):
        r = result()
        r["scorers"]["tagged"] = "000000000000f003"
        d = ro.compare(self.base(), ro.baseline_of(r))
        self.assertEqual(d.shape, [])
        self.assertIn("tagged-auto:p17.pdf", {ro.row_of(x) for x in d.labels})
        code, out = self.quiet(ro.update, self.base(), r, set())
        self.assertEqual(code, 1, out)
        code, out = self.quiet(ro.update, self.base(), r, set(), {"tagged-auto:p17.pdf"})
        self.assertEqual(code, 0, out)
        self.assertNotIn("worse_pages", self.base()["tagged-auto"]["p17.pdf"])


class FurnitureOut(unittest.TestCase):
    """furniture_out: running headers and footers out of place (step 4)."""

    # printed-rows --pieces of a page: a header in two pieces over two
    # columns, a footer in two pieces under them, and a turned notice
    PIECES = "\n".join(
        [
            "0\t1\tDigital Identity",
            "0\t1\tGuidelines",
            "1\t0\tleft column first line",
            "1\t0\tright column first line",
            "2\t0\tleft column last line",
            "2\t0\tright column last line",
            "3\t1\tPublication 17",
            "3\t1\t28",
            "-1\t1\tDraft for comment",
        ]
    )
    LEFT = ["left column first line", "left column last line"]
    RIGHT = ["right column first line", "right column last line"]

    def count(self, lines: list[str], pieces: str | None = None) -> int:
        return ro_score.furniture_out(pieces or self.PIECES, "\n".join(lines))

    def test_in_place(self):
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, *self.RIGHT, "Publication 17 28", "Draft for comment"]), 0)

    def test_a_footer_piece_between_two_columns_counts(self):
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, "Publication 17", *self.RIGHT, "28"]), 1)

    def test_the_same_piece_last_counts_nothing(self):
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, *self.RIGHT, "Publication 17", "28"]), 0)

    def test_a_header_piece_after_the_first_column_counts(self):
        self.assertEqual(self.count(["Digital Identity", *self.LEFT, "Guidelines", *self.RIGHT, "Publication 17 28"]), 1)

    def test_a_turned_margin_line_after_the_page_number_counts_nothing(self):
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, *self.RIGHT, "Publication 17 28", "Draft for comment"]), 0)
        # turned text that is not an artifact (a figure label) follows the footer by design too
        pieces = self.PIECES.replace("-1\t1\tDraft for comment", "-1\t0\tAxis label")
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, *self.RIGHT, "Publication 17 28", "Axis label"], pieces), 0)

    def test_a_table_header_marked_as_an_artifact_inside_the_body_counts_nothing(self):
        pieces = self.PIECES + "\n1\t1\tTable 108 (continued)"
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, "Table 108 (continued)", *self.RIGHT, "Publication 17 28"], pieces), 0)

    def test_a_footer_piece_glued_to_body_text_counts(self):
        self.assertEqual(self.count(["Digital Identity Guidelines", *self.LEFT, *self.RIGHT[:1], "right column last line Publication 17", "28"]), 1)

    def test_a_short_footer_piece_is_found_at_its_last_line(self):
        # "28" also stands alone in the body: the footer is the last one
        self.assertEqual(self.count(["Digital Identity Guidelines", "28", *self.LEFT, *self.RIGHT, "Publication 17", "28"]), 0)

    def test_a_body_line_made_of_turned_letters_is_still_body(self):
        # the NIST margin notice is turned; "factors" has only letters of it,
        # but it isn't made of whole turned runs, so it is body text after
        # the page number
        pieces = "\n".join(
            [
                "0\t0\tAuthenticators that combine",
                "1\t0\tfor both authentication",
                "2\t0\tfactors",
                "3\t1\t11",
                "-1\t1\tThis publication is available free of charge from: https://doi.org/10.6028/NIST.SP.800-63b",
            ]
        )
        notice = "This publication is available free of charge from: https://doi.org/10.6028/NIST.SP.800-63b"
        self.assertEqual(self.count(["Authenticators that combine", "for both authentication", "11", "factors", notice], pieces), 1)
        self.assertEqual(self.count(["Authenticators that combine", "for both authentication", "factors", "11", notice], pieces), 0)
        # turned text drawn a glyph per run is still turned text
        glyphs = "\n".join(f"-1\t1\t{c}" for c in "Draft")
        self.assertEqual(self.count(["Authenticators that combine", "for both authentication", "factors", "11", "D r a f t"], pieces.split("\n-1")[0] + "\n" + glyphs), 0)

    def test_a_page_without_artifacts_counts_nothing(self):
        self.assertEqual(self.count(["anything"], "1\t0\tbody"), 0)

    def test_furniture_out_ratchets(self):
        self.assertIn("furniture_out", ro.TAGGED_METRICS)
        self.assertIn("furniture_out", ro.LOWER_IS_BETTER)


@unittest.skipUnless(ro.CLI.exists() and (ro.DL / "p17.pdf").exists(), "needs the release CLI and the reading-order corpus")
class Orders(unittest.TestCase):
    """The bench reads each section in the order it names (review-1-4)."""

    def test_geometry_and_auto_differ_on_p17(self):
        pdf = ro.DL / "p17.pdf"
        self.assertNotEqual(ro.prasasti_text(pdf, "geometry"), ro.prasasti_text(pdf, "auto"))

    def test_unknown_order_stops(self):
        with self.assertRaises(ro.Stop):
            ro.prasasti_text(ro.DL / "p17.pdf", "sideways")


if __name__ == "__main__":
    unittest.main()
