#!/usr/bin/env python3
"""Build and run a reproducible maintenance review; preserve every command result."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.parse import urlencode

ROOT = Path(__file__).resolve().parents[1]


def score_summary(analysis, call_reports):
    """Keep metric populations separate; resolution coverage is not accuracy."""
    populations = defaultdict(list)
    for row in analysis["review"]["rankings"]:
        key = (row["language"], row["metric_id"], row["metric_definition_version"])
        populations[key].append(row)
    metrics = []
    for (language, metric, version), rows in sorted(populations.items()):
        scores = sorted(row["score"] for row in rows)
        # Nearest-rank quantiles: x[ceil(p*N)-1], computed only over measured values.
        metrics.append({
            "language": language, "metric": metric, "definition": version,
            "measured": len(scores), "minimum": scores[0], "maximum": scores[-1],
            **{f"p{p}": scores[max(0, math.ceil(p / 100 * len(scores)) - 1)] for p in (50, 90, 95)},
            "risk_bands": dict(sorted(Counter(row["risk"] for row in rows).items())),
        })
    calls = []
    for report in call_reports:
        coverage = report["coverage"]
        total = coverage["total_calls"]
        calls.append({
            "language": report["language"], "definitions": report["definitions"],
            **coverage,
            "exact_percent": round(100 * coverage["exact_calls"] / total, 2) if total else None,
        })
    return {"metrics": metrics, "call_resolution": calls,
            "limitations": ["Quantiles use nearest rank over measured callables only; unavailable and unsupported populations are reported separately.",
                            "Call resolution percentages describe collected written sites, not correctness, compiler equivalence or runtime coverage.",
                            "Metric scope and whole-repository graph scope differ; no aggregate quality score is calculated."]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", nargs="?", type=Path, default=ROOT)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--binary", type=Path, help="Use an existing binary instead of building")
    parser.add_argument("--match", action="append", default=[], help="Full-path regex for metric scope; graphs retain repository scope")
    args = parser.parse_args()
    repository = args.repository.resolve()
    output = args.output.resolve() if args.output else Path(tempfile.mkdtemp(prefix="codegraide-audit-"))
    if output == repository or repository in output.parents:
        parser.error("choose an output directory outside the repository")
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        parser.error("output directory must be empty")
    if args.binary:
        binary = args.binary.resolve()
    else:
        subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, check=True)
        binary = ROOT / "target/release/codegraide"
    runs = []

    def run(name, command):
        completed = subprocess.run([str(binary), *command], cwd=repository, capture_output=True)
        (output / name).write_bytes(completed.stdout)
        (output / (name + ".stderr")).write_bytes(completed.stderr)
        runs.append({"file": name, "arguments": command, "exit_code": completed.returncode})
        return completed

    def git(*arguments):
        result = subprocess.run(["git", *arguments], cwd=repository, capture_output=True)
        return result.stdout.decode(errors="replace").strip() if result.returncode == 0 else None

    selection = [part for pattern in args.match for part in ("--match", pattern)]
    run("inventory.json", ["inventory", ".", "--format", "json"])
    result = run("analysis.json", ["analyze", ".", "--format", "json", *selection])
    if not result.stdout:
        (output / "runs.json").write_text(json.dumps(runs, indent=2))
        raise SystemExit(f"Analysis failed; see {output}")
    analysis = json.loads(result.stdout)
    run("dependencies.json", ["dependencies", ".", "--format", "json"])
    run("dependency-export.txt", ["dependencies", ".", "--format", "html", "--output", str(output / "dependencies")])
    languages = sorted(run["language"] for run in analysis["analyzers"] if "call-references" in run["capabilities"])
    call_reports = []
    for language in languages:
        call_result = run(f"calls-{language}.json", ["calls", ".", "--language", language, "--format", "json"])
        if call_result.returncode == 0:
            call_reports.append(json.loads(call_result.stdout))
        run(f"calls-{language}.html", ["calls", ".", "--language", language, "--format", "html", "--include-source"])
    accuracy = None
    if repository == ROOT:
        command = [sys.executable, str(ROOT / "scripts/audit_rust_accuracy.py"),
                   "--binary", str(binary), "--output", str(output / "accuracy")]
        completed = subprocess.run(command, cwd=ROOT, capture_output=True)
        (output / "accuracy-run.stdout").write_bytes(completed.stdout)
        (output / "accuracy-run.stderr").write_bytes(completed.stderr)
        runs.append({"file": "accuracy/accuracy.json", "arguments": command, "exit_code": completed.returncode})
        report = output / "accuracy/accuracy.json"
        if report.exists():
            accuracy = json.loads(report.read_text())["summary"]
    provenance = {
        "head": git("rev-parse", "HEAD"), "working_tree": git("status", "--porcelain"),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "metric_selection": args.match or ["all inventoried files"],
        "graph_selection": "whole repository, default ignore rules; may include tests and fixtures",
        "analyzers": [{key: run[key] for key in ("id", "language", "version")} for run in analysis["analyzers"]],
    }
    (output / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n")
    (output / "runs.json").write_text(json.dumps(runs, indent=2) + "\n")
    review = analysis["review"]
    scores = score_summary(analysis, call_reports)
    (output / "scores.json").write_text(json.dumps(scores, indent=2) + "\n")
    lines = ["# Maintenance review", "", f"Review status: **{review['status']}**.", "", "Metric scope: " + repr(provenance["metric_selection"]), "", "Graph scope: " + provenance["graph_selection"], "", "Coverage: `" + json.dumps(review["coverage"], sort_keys=True) + "`.", "", "These are separate signals, not an overall quality grade. Graph edges describe collected written references; unresolved calls and unsupported source remain limitations.", "", "[Dependency explorer](dependencies/index.html) · [Full analysis](analysis.json) · [Provenance](provenance.json) · [Commands and exit codes](runs.json)", "", "## Top complexity evidence", "", "| Symbol | Location | Score | Graph/source |", "|---|---|---:|---|"]
    for ranking in review["rankings"][:20]:
        path, line = ranking["path"], ranking["span"]["start"]["line"]
        name = ranking["qualified_name"].replace("|", "\\|")
        target = f"calls-{ranking['language']}.html?" + urlencode({"path": path, "line": line})
        lines.append(f"| {name} | {path}:{line} | {ranking['score']} | [Inspect]({target}) |")
    lines += ["", "## Score distributions and resolution coverage", "", "[Machine-readable populations and formulas](scores.json)", "", "```json", json.dumps(scores, indent=2), "```"]
    if accuracy is not None:
        lines += ["", "## Labeled Rust regression corpus", "", "[Cases, compiler/runtime results and scoring definitions](accuracy/accuracy.json)", "", "These agent-authored labels are not independent certification or a repository-wide accuracy estimate. Positive abstentions lower recovery and remain visible; wrong claims and broken fixtures fail verification.", "", "```json", json.dumps(accuracy, indent=2), "```"]
    lines += ["", "## Documentation populations", "", "Written-public means analyzer-declared interface intent, not proven effective export visibility. Tests are counted separately from the default coverage denominator.", "", "```json", json.dumps(analysis["documentation_coverage"].get("by_audience", {}), indent=2), "```", "", "## Follow-up", "", "Use review-context for committed changes; its complete reference index supports --symbol and --body continuation when bodies exceed the budget. Churn/hotspot and ERD analysis are not implemented by this preset."]
    (output / "audit.md").write_text("\n".join(lines) + "\n")
    print(output / "audit.md")
    failures = [run for run in runs if run["exit_code"] not in (0, 10, 11)]
    if failures:
        raise SystemExit(f"Some reports failed; inspect runs.json in {output}")


if __name__ == "__main__":
    main()
