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
        self.assertEqual(ro.tagged_scorer_hash(), ro.tree_hash([ro.BLOCK_SCORE]))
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
    """Printed lines torn apart, seen against pdftotext -layout (review-2-2 findings 1 and 5)."""

    # an algorithm step and its comment, and a line of two prose columns
    PRINTED = "17: ê ← NTT(e)          ▷ run NTT k times\n" "Left column line one     Right column line one\n" "1     x\n"

    def test_pairs_of_a_printed_line(self):
        self.assertEqual(ro.row_pairs(self.PRINTED), ["17entte" + "runnttktimes", "leftcolumnlineone" + "rightcolumnlineone"])

    def test_a_statement_torn_from_its_comment_counts(self):
        kept = "17: e ← NTT(e)̂ ▷ run NTT k times\nLeft column line one Right column line one"
        torn = "17: e ← ̂ NTT(e)\n18: x\n▷ run NTT k times\nLeft column line one\nLeft column line two\nRight column line one"
        self.assertEqual(ro.torn_rows(self.PRINTED, kept), 0)
        self.assertEqual(ro.torn_rows(self.PRINTED, torn), 2)

    def test_a_row_on_two_output_lines_next_to_each_other_is_not_torn(self):
        # white space is not scored: only a pair with other text between its halves is torn
        self.assertEqual(ro.torn_rows("Left column line one     Right column line one", "Left column line one\nRight column line one"), 0)

    def test_an_accent_is_not_part_of_the_line(self):
        # NFKC would compose e and U+0302 into one letter and miss the row
        self.assertEqual(ro.bare("ê"), "e")
        self.assertEqual(ro.bare("\U0001d41e"), "e")

    def test_worse_pages(self):
        geometry = [(1, 0, 0, 0), (0, 2, 0, 0), (0, 0, 0, 3)]
        auto = [(0, 0, 0, 0), (0, 2, 1, 0), (0, 0, 0, 4)]
        self.assertEqual(ro.worse_pages(geometry, auto), 2)
        self.assertEqual(ro.worse_pages(geometry, geometry), 0)

    def test_metrics_are_ratcheted(self):
        self.assertLessEqual({"torn_rows", "worse_pages"}, ro.LOWER_IS_BETTER)
        self.assertLessEqual({"torn_rows", "worse_pages"}, set(ro.TAGGED_METRICS))
        self.assertEqual(set(ro.WITNESS_METRICS), {"torn_rows", "worse_pages"})


class Witness(unittest.TestCase):
    """The torn rows depend on the pdftotext they were measured with."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.saved = (ro.ROOT, ro.BASELINE, ro.in_ci)
        ro.in_ci = lambda: False
        ro.ROOT = Path(self.tmp.name)
        ro.BASELINE = ro.ROOT / "baseline.json"
        ro.BASELINE.write_text(ro.dump_baseline(ro.baseline_of(self.run_with("pdftotext version 24.02.0", 26, 5))))

    def tearDown(self):
        ro.ROOT, ro.BASELINE, ro.in_ci = self.saved
        self.tmp.cleanup()

    @staticmethod
    def run_with(witness: str, torn: int, worse: int) -> dict:
        r = result()
        r["witness"] = witness
        r["tagged-geometry"]["p17.pdf"]["torn_rows"] = 20
        r["tagged-auto"]["p17.pdf"].update(torn_rows=torn, worse_pages=worse)
        return r

    def quiet(self, fn, *args) -> tuple[int, str]:
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = fn(*args)
        return code, out.getvalue()

    def base(self) -> dict:
        return json.loads(ro.BASELINE.read_text())

    def test_baseline_names_its_witness(self):
        self.assertEqual(self.base()["witness"], "pdftotext version 24.02.0")

    def test_same_witness_is_enforced(self):
        d = ro.compare(self.base(), ro.baseline_of(self.run_with("pdftotext version 24.02.0", 42, 5)))
        self.assertIn("WORSE tagged-auto:p17.pdf torn_rows 26 -> 42", d.worse)
        d = ro.compare(self.base(), ro.baseline_of(self.run_with("pdftotext version 24.02.0", 26, 6)))
        self.assertIn("WORSE tagged-auto:p17.pdf worse_pages 5 -> 6", d.worse)

    def test_another_witness_only_warns_locally(self):
        code, out = self.quiet(ro.check, self.base(), self.run_with("pdftotext version 26.12.0", 42, 9))
        self.assertEqual(code, 0, out)
        self.assertIn("warning: tagged-auto:p17.pdf torn_rows 26 -> 42", out)

    def test_another_witness_fails_in_ci(self):
        ro.in_ci = lambda: True
        code, out = self.quiet(ro.check, self.base(), self.run_with("pdftotext version 26.12.0", 26, 5))
        self.assertEqual(code, 1)
        self.assertIn("pdftotext", out)

    def test_update_keeps_the_witness_numbers_of_another_pdftotext(self):
        r = self.run_with("pdftotext version 26.12.0", 42, 9)
        r["tagged-auto"]["p17.pdf"]["broken"] = 0
        code, out = self.quiet(ro.update, self.base(), r, set())
        self.assertEqual(code, 0, out)
        b = self.base()
        self.assertEqual(b["witness"], "pdftotext version 24.02.0")
        self.assertEqual((b["tagged-auto"]["p17.pdf"]["torn_rows"], b["tagged-auto"]["p17.pdf"]["worse_pages"]), (26, 5))

    def test_update_from_a_results_file_takes_its_witness(self):
        code, out = self.quiet(ro.update, self.base(), self.run_with("pdftotext version 25.03.0", 24, 4), set(), set(), False, True)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.base()["witness"], "pdftotext version 25.03.0")
        self.assertEqual(self.base()["tagged-auto"]["p17.pdf"]["torn_rows"], 24)
        self.assertIn("WITNESS", out)

    def test_diff_names_a_new_witness(self):
        new = ro.baseline_of(self.run_with("pdftotext version 25.03.0", 26, 5))
        self.assertIn("WITNESS pdftotext version 24.02.0 -> pdftotext version 25.03.0", ro.baseline_diff(self.base(), new))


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
