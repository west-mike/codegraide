"""Check that the scorer exposes missing evidence and rejects incorrect claims."""
import importlib.util
from pathlib import Path
import unittest
import json
import tempfile
import hashlib

spec = importlib.util.spec_from_file_location("call_corpus", Path(__file__).resolve().parents[1] / "audit_rust_accuracy.py")
corpus = importlib.util.module_from_spec(spec)
spec.loader.exec_module(corpus)


class ClaimScoring(unittest.TestCase):
    def result(self, expected, actual, target="project::target", actual_target="project::target"):
        report = {"nodes": [{"id": "target", "selector": actual_target}], "relations": [{
            "target": "target", "kind": actual,
            "evidence": [{"source_path": "src/main.rs", "line": 3, "callee": "invoke"}],
        }]}
        case = {"id": "test", "line": 3, "callee": "invoke", "expected": expected, "target": target}
        return corpus.evaluate(report, [case])[0]["result"]

    def test_wrong_target_is_not_recovered(self):
        self.assertEqual(self.result("exact", "exact", actual_target="other::target"), "wrong-claim")

    def test_stronger_certainty_is_not_silently_accepted(self):
        self.assertEqual(self.result("inferred", "exact"), "overstated-certainty")

    def test_weaker_correct_target_retains_recovery(self):
        self.assertEqual(self.result("exact", "inferred"), "correct-claim")

    def test_positive_abstention_remains_a_coverage_gap(self):
        for actual in ("unresolved", "unavailable", "ambiguous"):
            self.assertEqual(self.result("exact", actual), "abstention")

    def test_dynamic_cases_reject_target_guesses(self):
        self.assertEqual(self.result("dynamic", "unresolved", target=None), "correct-abstention")
        self.assertEqual(self.result("dynamic", "exact", target=None), "wrong-claim")

    def test_external_is_not_a_substitute_for_a_known_local_target(self):
        self.assertEqual(self.result("exact", "external"), "wrong-claim")

    def test_missing_or_duplicate_sites_fail_closed(self):
        case = {"line": 3, "callee": "invoke", "expected": "exact", "target": "project::target"}
        report = {"nodes": [], "relations": []}
        self.assertEqual(corpus.evaluate(report, [case])[0]["result"], "missing-or-duplicate-evidence")
        report = {"nodes": [{"id": "target", "selector": "project::target"}], "relations": [{
            "target": "target", "kind": "exact", "evidence": [
                {"source_path": "src/main.rs", "line": 3, "callee": "invoke"},
                {"source_path": "src/main.rs", "line": 3, "callee": "invoke"},
            ],
        }]}
        self.assertEqual(corpus.evaluate(report, [case])[0]["result"], "missing-or-duplicate-evidence")


class ProjectFixtures(unittest.TestCase):
    def test_identical_coordinates_in_different_files_are_independent(self):
        report = {"nodes": [{"id": "a", "selector": "A"}, {"id": "b", "selector": "B"}],
                  "relations": [{"target": key, "kind": "exact", "evidence": [
                      {"source_path": f"src/{key}.rs", "line": 3, "callee": "invoke"}
                  ]} for key in ["a", "b"]]}
        cases = [{"id": "same", "source_path": f"src/{key}.rs", "line": 3, "callee": "invoke",
                  "expected": "exact", "target": key.upper()} for key in ["a", "b"]]
        self.assertEqual([r["result"] for r in corpus.evaluate(report, cases)], ["correct-claim", "correct-claim"])
        report["relations"].pop(0)
        self.assertEqual([r["result"] for r in corpus.evaluate(report, cases)], ["missing-or-duplicate-evidence", "correct-claim"])

    def test_project_inputs_and_per_file_labels_are_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            data = b"invoke(); // @call same | invoke | dynamic | -\n"
            (root / "Cargo.toml").write_text("[package]\nname='sample'\n")
            (root / "a.rs").write_bytes(data)
            (root / "b.rs").write_bytes(data)
            manifest = {"files": ["Cargo.toml", "a.rs", "b.rs"], "labels": {"a.rs": 1, "b.rs": 1}}
            (root / "fixture.json").write_text(json.dumps(manifest))
            fixture = corpus.project_fixture(root)
            self.assertTrue(fixture.cargo)
            self.assertEqual([case["source_path"] for case in fixture.cases], ["a.rs", "b.rs"])
            self.assertEqual(fixture.files["a.rs"], data)
            self.assertEqual(fixture.provenance["source_files_sha256"]["b.rs"], hashlib.sha256(data).hexdigest())
            manifest["labels"]["a.rs"] = 2
            (root / "fixture.json").write_text(json.dumps(manifest))
            with self.assertRaisesRegex(ValueError, "expected 2 labels"):
                corpus.project_fixture(root)

    def test_project_manifest_rejects_unlisted_labels_and_invalid_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text("")
            for manifest, message in [
                ({"files": ["Cargo.toml"], "labels": {"absent.rs": 1}}, "not a fixture file"),
                ({"files": ["Cargo.toml", "../outside.rs"], "labels": {}}, "must be relative"),
                ({"files": ["Cargo.toml", "Cargo.toml"], "labels": {}}, "must be unique"),
            ]:
                (root / "fixture.json").write_text(json.dumps(manifest))
                with self.assertRaisesRegex(ValueError, message):
                    corpus.project_fixture(root)


if __name__ == "__main__":
    unittest.main()
