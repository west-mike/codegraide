#!/usr/bin/env python3
"""Compile/run labeled Rust fixtures and score claims separately from abstentions."""
import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/analyzers/rust/tests/fixtures"
FIXTURE_CASES = {"binding_scopes.rs": 9, "named_imports.rs": 5, "self_constructors.rs": 9,
                 "type_aliases.rs": 11, "prelude_boundaries.rs": 11, "standard_namespaces.rs": 4, "block_scopes.rs": 4, "local_imports.rs": 8, "receiver_origins.rs": 4, "literal_receivers.rs": 4, "lifetime_receivers.rs": 7, "implementation_owners.rs": 2, "trait_self_precedence.rs": 3, "member_self_precedence.rs": 15, "parameter_implementations.rs": 11, "reference_aliases.rs": 5, "copy_bounds.rs": 3, "qualified_copy_bounds.rs": 6, "named_writer_aliases.rs": 4, "prelude_type_receivers.rs": 7, "glob_exports.rs": 5, "associated_traits.rs": 4, "qualified_prelude_types.rs": 5, "qualified_prelude_vectors.rs": 5, "alias_receiver_origins.rs": 1, "caller_trait_aliases.rs": 3, "imported_aliases.rs": 3, "separate_implementations.rs": 5, "borrowed_implementations.rs": 6, "owned_implementations.rs": 8, "constructor_receivers.rs": 7, "default_implementations.rs": 4, "same_module_defaults.rs": 3, "lifetime_implementations.rs": 3, "mutable_bindings.rs": 3, "external_trait_competition.rs": 4, "owned_standard_boundaries.rs": 4, "trait_value_namespaces.rs": 2, "lexical_trait_namespaces.rs": 5, "standard_type_values.rs": 6, "implicit_trait_values.rs": 4, "nominal_type_values.rs": 2, "receiver_type_values.rs": 2, "bound_conjunction.rs": 2, "member_lints.rs": 1, "conditional_identity.rs": 1}


def labels(source, source_path=None):
    result = []
    for line, text in enumerate(source.splitlines(), 1):
        if "// @call " in text:
            key, callee, expected, target = (part.strip() for part in text.split("// @call ", 1)[1].split("|"))
            if expected not in {"exact", "inferred", "external", "dynamic"}:
                raise ValueError(f"unknown outcome {expected}")
            result.append({"id": key, "line": line, "callee": callee,
                           "expected": expected, "target": None if target == "-" else target})
    if not result or len({r["id"] for r in result}) != len(result):
        raise ValueError("fixture labels must be nonempty and unique")
    if source_path is not None:
        for case in result:
            case["source_path"] = source_path
    return result


@dataclass
class Fixture:
    name: str
    files: dict[str, bytes]
    cases: list[dict]
    provenance: dict
    cargo: bool = False


def project_fixture(directory):
    manifest = json.loads((directory / "fixture.json").read_text())
    paths = manifest["files"]
    if len(set(paths)) != len(paths):
        raise ValueError("project fixture files must be unique")
    for path in paths:
        if Path(path).is_absolute() or ".." in Path(path).parts:
            raise ValueError(f"project fixture path must be relative: {path}")
    files = {path: (directory / path).read_bytes() for path in paths}
    if "Cargo.toml" not in files:
        raise ValueError("project fixture requires Cargo.toml")
    cases = []
    for path, expected_count in manifest["labels"].items():
        if path not in files:
            raise ValueError(f"labeled source is not a fixture file: {path}")
        found = labels(files[path].decode(), path)
        if len(found) != expected_count:
            raise ValueError(f"{path}: expected {expected_count} labels, found {len(found)}")
        cases.extend(found)
    if not cases:
        raise ValueError("project fixture must contain labels")
    provenance = {"source_files_sha256": {path: hashlib.sha256(data).hexdigest()
                                         for path, data in sorted(files.items())}}
    return Fixture(directory.name, files, cases, provenance, cargo=True)


def fixtures():
    for name, expected_count in FIXTURE_CASES.items():
        source = (FIXTURES / name).read_text()
        expected = labels(source)
        if len(expected) != expected_count:
            raise ValueError(f"{name}: expected {expected_count} labels, found {len(expected)}; review the corpus roster")
        yield Fixture(name, {"src/main.rs": source.encode(), "Cargo.toml":
                            b"[package]\nname='corpus'\nversion='0.1.0'\nedition='2024'\n"},
                      expected, {"source_sha256": hashlib.sha256(source.encode()).hexdigest()})
    yield project_fixture(FIXTURES / "default_attributes_project")


def evaluate(report, cases):
    """Consume the shared call JSON model; no Rust syntax or parser access."""
    nodes = {node["id"]: node for node in report["nodes"]}
    evidence = {}
    for relation in report["relations"]:
        for site in relation["evidence"]:
            evidence.setdefault((site["source_path"], site["line"], site["callee"]), []).append({
                "kind": relation["kind"], "target": nodes[relation["target"]]["selector"],
            })
    results = []
    for case in cases:
        candidates = evidence.get((case.get("source_path", "src/main.rs"), case["line"], case["callee"]), [])
        if len(candidates) != 1:
            results.append({**case, "result": "missing-or-duplicate-evidence", "actual": candidates})
            continue
        actual = candidates[0]
        kind, expected = actual["kind"], case["expected"]
        if kind in {"unresolved", "unavailable", "ambiguous"}:
            outcome = "correct-abstention" if expected == "dynamic" else "abstention"
        elif expected == "external" and kind == "external":
            outcome = "correct-claim"
        elif kind in {"exact", "inferred"} and actual["target"] == case["target"]:
            outcome = "overstated-certainty" if kind == "exact" and expected != "exact" else "correct-claim"
        else:
            outcome = "wrong-claim"
        results.append({**case, "result": outcome, "actual": actual})
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()
    output = args.output.resolve() if args.output else Path(tempfile.mkdtemp(prefix="codegraide-accuracy-"))
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        parser.error("output directory must be empty")
    records, commands, failures = [], [], []

    def run(command, cwd, name):
        completed = subprocess.run([str(v) for v in command], cwd=cwd, capture_output=True, timeout=60)
        (output / (name + ".stdout")).write_bytes(completed.stdout)
        (output / (name + ".stderr")).write_bytes(completed.stderr)
        commands.append({"command": [str(v) for v in command], "exit_code": completed.returncode, "output": name, "cwd": str(cwd)})
        if completed.returncode:
            raise RuntimeError(f"{name} failed with exit {completed.returncode}")
        return completed.stdout

    compiler = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=True).stdout.strip()
    for fixture in fixtures():
        name, expected = fixture.name, fixture.cases
        if fixture.cargo:
            for relative, data in fixture.files.items():
                saved = output / "inputs" / name / relative
                saved.parent.mkdir(parents=True, exist_ok=True)
                saved.write_bytes(data)
        try:
            with tempfile.TemporaryDirectory(prefix="codegraide-rust-fixture-") as temporary:
                project = Path(temporary)
                for relative, data in fixture.files.items():
                    path = project / relative
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(data)
                if fixture.cargo:
                    run(["cargo", "build", "--offline", "--quiet"], project, name + "-compile")
                    run(["cargo", "run", "--offline", "--quiet"], project, name + "-runtime")
                else:
                    executable = project / "fixture"
                    run(["rustc", "--edition=2024", "src/main.rs", "-o", executable], project, name + "-compile")
                    run([executable], project, name + "-runtime")
                raw = run([binary, "calls", ".", "--language", "rust", "--format", "json"], project, name + "-calls")
                results = evaluate(json.loads(raw), expected)
        except (RuntimeError, subprocess.TimeoutExpired) as error:
            failures.append({"fixture": name, "error": str(error)})
            results = [{**case, "result": "fixture-failure"} for case in expected]
        records.append({"fixture": name, **fixture.provenance, "cases": results})
    counts = Counter(case["result"] for record in records for case in record["cases"])
    claims = counts["correct-claim"] + counts["wrong-claim"] + counts["overstated-certainty"]
    positives = sum(case["expected"] != "dynamic" for record in records for case in record["cases"])
    summary = {
        "cases": sum(counts.values()), "results": dict(sorted(counts.items())),
        "claim_agreement_percent": round(100 * counts["correct-claim"] / claims, 2) if claims else None,
        "known_target_recovery_percent": round(100 * counts["correct-claim"] / positives, 2) if positives else None,
    }
    result = {"definition": "labeled-call-claims-v1", "compiler": compiler,
              "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "summary": summary,
              "limitations": ["Agent-authored regression labels are not an independent corpus certification.",
                              "Compiler/runtime checks validate fixture behavior, not every static target label automatically.",
                              "Agreement divides correct claims by all exact/inferred/external claims on labeled sites; recovery divides correct claims by known-target labels.",
                              "Dynamic labels (including required macro expansion) check conservative abstention; ambiguous/unavailable/unresolved positive sites reduce recovery.",
                              "Missing/duplicate evidence and fixture failures fail the run. Unlabeled sites are excluded; these percentages do not estimate repository-wide accuracy."],
              "fixtures": records, "failures": failures, "commands": commands}
    (output / "accuracy.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(summary, sort_keys=True))
    print(output / "accuracy.json")
    if failures or any(counts[k] for k in ("wrong-claim", "overstated-certainty", "missing-or-duplicate-evidence", "fixture-failure")):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
