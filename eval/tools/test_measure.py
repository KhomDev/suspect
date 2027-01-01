#!/usr/bin/env python3
from __future__ import annotations

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import contamination_check  # noqa: E402
import measure  # noqa: E402


def hyp(i="SX01-1", mech="account-relation-unchecked", gen="SX01", file="src/lib.rs", s=10, e=12):
    return {"id": i, "generator": gen, "mechanism": mech,
            "where": [{"file": file, "start": s, "end": e}], "entry_points": []}


class RecallTests(unittest.TestCase):
    def test_wilson_n_below_five_is_none(self):
        self.assertIsNone(measure.wilson(1, 4))
        self.assertIsNone(measure.wilson(0, 0))

    def test_wilson_contains_rate(self):
        lo, hi = measure.wilson(40, 100)
        self.assertLess(lo, 0.40)
        self.assertGreater(hi, 0.40)

    def test_b1_orders_by_sink_count_then_file(self):
        ir = {"entry_points": [
            {"name": "a", "span": {"file": "f", "start": 2}, "sinks": []},
            {"name": "b", "span": {"file": "f", "start": 1}, "sinks": [1]},
        ]}
        self.assertEqual(measure.b1_items(ir, ["m1"])[0]["entry_points"], ["b"])

    def test_b2_is_deterministic_and_a_permutation(self):
        items = [{"id": i} for i in range(20)]
        a = measure.b2_items(items)
        b = measure.b2_items(items)
        self.assertEqual(a, b)
        self.assertEqual(sorted(x["id"] for x in a), list(range(20)))
        self.assertNotEqual([x["id"] for x in a], list(range(20)))

    def test_first_hit_rank_is_one_based_and_none_when_absent(self):
        unit = {"mechanism": "account-relation-unchecked",
                "gt_spans": [{"file": "src/lib.rs", "line_start": 10, "line_end": 20}]}
        good = hyp()
        bad = hyp(mech="rounding-precision")
        self.assertEqual(measure.first_hit_rank([bad, good], unit, set(), None, {}), 2)
        self.assertIsNone(measure.first_hit_rank([bad], unit, set(), None, {}))
        self.assertIsNone(measure.first_hit_rank([good], unit, set(), 0, {}))

    def test_entry_point_intersection_is_a_location_hit(self):
        unit = {"mechanism": "account-relation-unchecked",
                "gt_spans": [{"file": "other.rs", "line_start": 1, "line_end": 2}]}
        h = {"id": "x", "generator": "SX01", "mechanism": "account-relation-unchecked",
             "where": [], "entry_points": ["go"]}
        self.assertTrue(measure.is_hit(h, unit, {"go"}, {}))
        self.assertFalse(measure.is_hit(h, unit, set(), {}))

    def test_load_vocab_parses_extension_blocks_and_their_mapping(self):
        # Regression: the id/maps_to regex assumed adjacency, so extensions
        # were silently dropped and mechanism matching ignored maps_to.
        ids, mapping = measure.load_vocab(Path("vocab/mechanisms.yaml"))
        self.assertIn("stale-state", ids)
        self.assertIn("account-owner-unchecked", ids)
        self.assertEqual(mapping["stale-state"], "accounting-desync")
        self.assertEqual(mapping["account-owner-unchecked"], "access-control")
        self.assertEqual(mapping["rounding-precision"], "rounding-precision")
        self.assertTrue(measure.mechanism_matches("accounting-desync", "stale-state", mapping))

    def test_gt_instructions_span_and_name_fallback(self):
        ir = {"entry_points": [
            {"name": "go", "span": {"file": "src/lib.rs", "start": 1, "end": 9},
             "handler": "crate::go", "handler_spans": [], "accounts": []},
            {"name": "other", "span": {"file": "src/other.rs", "start": 1, "end": 9},
             "handler": "crate::apply", "handler_spans": [{"file": "src/other.rs", "start": 1, "end": 9}],
             "accounts": []},
        ]}
        spans = [{"file": "src/lib.rs", "line_start": 3, "line_end": 4}]
        self.assertEqual(measure.gt_instructions(ir, spans), {"go"})
        name = [{"file": "src/other.rs", "function": "apply"}]
        self.assertEqual(measure.gt_instructions(ir, name), {"other"})


class SummarizeTests(unittest.TestCase):
    def setUp(self):
        path = Path(__file__).resolve().parent / "fixtures" / "measure" / "rows.json"
        self.fixture = json.loads(path.read_text(encoding="utf-8"))

    def test_unsupported_and_failed_count_as_misses(self):
        s = measure.summarize(self.fixture["rows"], 25)
        exp = self.fixture["expected_summary"]
        self.assertEqual(s["n"], exp["n"])  # not-fetched excluded; unsupported/failed included
        self.assertEqual(s["cells"]["suspect"]["k"], exp["suspect"]["k"])
        self.assertEqual(s["cells"]["suspect"]["n"], exp["suspect"]["n"])
        self.assertEqual(s["cells"]["b1"]["k"], exp["b1"]["k"])
        self.assertEqual(s["cells"]["unsupported framework"]["n"], exp["unsupported_framework_n"])
        self.assertEqual(s["cells"]["scan failed"]["n"], exp["scan_failed_n"])
        self.assertEqual(s["not_fetched"], exp["not_fetched"])
        self.assertEqual(s["by_status"], {"ok": 1, "unsupported framework": 1, "scan failed": 1, "not fetched": 1})

    def test_rate_and_interval_use_primary_n(self):
        s = measure.summarize(self.fixture["rows"], 25)
        self.assertAlmostEqual(s["cells"]["suspect"]["rate"], 1 / 3)
        self.assertIsNone(s["cells"]["suspect"]["wilson"])  # n < 5
        self.assertAlmostEqual(s["suspect_minus_b1"], 0.0)

    def test_non_ok_rows_carry_a_cluster_for_the_bootstrap(self):
        rows = [r for r in self.fixture["rows"]]
        rows.append({"unit_id": "fx-ok2", "status": "ok", "cluster": "fx-a",
                     "suspect_hit": False, "b1_hit": False, "b2_hit": False})
        s = measure.summarize(rows, 25)
        lo, hi = s["bootstrap_suspect"]
        self.assertLessEqual(lo, hi)
        self.assertTrue(0.0 <= lo and hi <= 1.0)

    def test_empty_input(self):
        s = measure.summarize([], 25)
        self.assertEqual(s["n"], 0)
        self.assertIsNone(s["cells"]["suspect"]["rate"])


class PlantedTests(unittest.TestCase):
    def setUp(self):
        _, self.mapping = measure.load_vocab(Path("vocab/mechanisms.yaml"))

    def entry(self, mid, orig, mut, op="drop_has_one", cls="account-relation-unchecked", s=10, e=12):
        return {"mutant_id": mid, "operator": op, "class": cls, "file": "src/lib.rs",
                "line_start": s, "line_end": e,
                "original_hypotheses": orig, "mutant_hypotheses": mut}

    def test_specific_new_hypothesis_is_a_detection(self):
        orig = [hyp("SX06-a", "accounting-desync", "SX06", s=1, e=2)]
        e = self.entry("m1", orig, orig + [hyp("SX01-new")])
        s = measure.score_planted_entry(e, self.mapping)
        self.assertTrue(s["detected"])
        self.assertEqual(s["detect_rank"], 2)
        self.assertFalse(s["no_new_hypothesis"])

    def test_no_change_is_flagged(self):
        orig = [hyp("SX06-a", "accounting-desync", "SX06", s=1, e=2)]
        s = measure.score_planted_entry(self.entry("m2", orig, list(orig)), self.mapping)
        self.assertFalse(s["detected"])
        self.assertTrue(s["no_new_hypothesis"])

    def test_new_hypothesis_elsewhere_is_not_a_detection(self):
        orig = [hyp("SX06-a", "accounting-desync", "SX06", s=1, e=2)]
        s = measure.score_planted_entry(
            self.entry("m3", orig, orig + [hyp("SX01-far", s=50, e=52)]), self.mapping
        )
        self.assertFalse(s["detected"])
        self.assertEqual(s["n_new"], 1)

    def test_shared_hypothesis_is_not_mutant_specific(self):
        shared = [hyp("SX01-shared")]
        s = measure.score_planted_entry(self.entry("m4", shared, list(shared)), self.mapping)
        self.assertFalse(s["detected"])
        self.assertEqual(s["n_new"], 0)  # shared: nothing is mutant-specific

    def test_aggregate_per_operator(self):
        orig = []
        a = self.entry("a", orig, [hyp("SX01-a")], op="drop_has_one")
        b = self.entry("b", orig, [], op="drop_seeds")
        agg = measure.summarize_planted([a, b], self.mapping)
        self.assertEqual(agg["per_operator"]["drop_has_one"]["k"], 1)
        self.assertEqual(agg["per_operator"]["drop_seeds"]["k"], 0)
        self.assertEqual(agg["no_new_hypothesis"]["k"], 1)  # b changed nothing


class CorpusCoverageTests(unittest.TestCase):
    def test_discovery_lists_every_recall_inventory(self):
        import tempfile

        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "recall-sol-v1").mkdir()
            (root / "recall-sol-v1/inventory.json").write_text("{}", encoding="utf-8")
            (root / "recall-sol-v2").mkdir()
            (root / "recall-sol-v2/inventory.json").write_text("{}", encoding="utf-8")
            (root / "recall-evm-v1").mkdir()  # no inventory: not a sealed corpus
            (root / "not-a-corpus").mkdir()
            (root / "not-a-corpus/inventory.json").write_text("{}", encoding="utf-8")
            found = [Path(p).parent.name for p in measure.corpus_inventories(root)]
            self.assertEqual(found, ["recall-sol-v1", "recall-sol-v2"])

    def test_a_subset_run_names_the_missing_corpora(self):
        avail = [
            "eval/recall-sol-v1/inventory.json",
            "eval/recall-sol-v2/inventory.json",
            "eval/recall-sol-v3/inventory.json",
        ]
        missing = measure.missing_inventories([avail[0]], avail)
        self.assertEqual(missing, avail[1:])

    def test_a_complete_run_names_nothing_missing(self):
        avail = ["eval/recall-sol-v1/inventory.json", "eval/recall-sol-v2/inventory.json"]
        self.assertEqual(measure.missing_inventories(avail, avail), [])

    def test_equivalent_paths_are_not_missing(self):
        # A run may pass `./eval/...` or an absolute path; neither is a subset.
        avail = [str(Path("eval/recall-sol-v1/inventory.json").resolve())]
        given = ["./eval/recall-sol-v1/inventory.json"]
        self.assertEqual(measure.missing_inventories(given, avail), [])


class SensitiveRepoTests(unittest.TestCase):
    def test_a_repo_is_found_by_its_whole_name(self):
        for line in (
            "`buy_now` in marketplace",
            "tensor-foundation/marketplace: `buy_now`",
            '"repo": "https://github.com/tensor-foundation/marketplace.git"',
            "the marketplace's `buy_now`",
        ):
            self.assertTrue(contamination_check.names_the_repo(line, "marketplace"), line)

    def test_a_repo_name_inside_an_identifier_is_not_the_repo(self):
        for line in ("`marketplace_authority`", "`old_marketplace`", "marketplaces"):
            self.assertFalse(contamination_check.names_the_repo(line, "marketplace"), line)


class ScaleTests(unittest.TestCase):
    def test_summary_math_and_budgets(self):
        rows = [
            {"repo_id": "a", "loc": 1000, "hypotheses": 5, "seconds": 10.0, "peak_mb": 100.0,
             "cells_total": 10, "cells_not_examined": 2,
             "unknown_reasons": {"body not resolved": 1}, "deterministic": True, "panic": False},
            {"repo_id": "b", "loc": 2000, "hypotheses": 3, "seconds": 70.0, "peak_mb": 1700.0,
             "cells_total": 20, "cells_not_examined": 0,
             "unknown_reasons": {"body not resolved": 2, "no accounts": 1},
             "deterministic": False, "panic": False},
        ]
        s = measure.summarize_scale(rows)
        self.assertEqual(s["loc_total"], 3000)
        self.assertAlmostEqual(s["hypotheses_per_kloc"], 8 / 3)
        self.assertEqual(s["over_time_budget"], ["b"])
        self.assertEqual(s["over_mem_budget"], ["b"])
        self.assertEqual(s["determinism_failures"], ["b"])
        self.assertEqual(s["not_examined"]["cells"], 2)


if __name__ == "__main__":
    unittest.main(verbosity=2)
