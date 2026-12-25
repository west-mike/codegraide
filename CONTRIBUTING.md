# Contributing to codegraide

The project currently is focused on clarity, learning, and deterministic analysis rather than breadth of functionality.

Before proposing a feature, open an issue describing the user problem, intended behavior, explicit non-goals, error cases, and representative test inputs. Proposals should include their exact formula, unit, scope, aggregation method, provenance, and known limitations.

Keep changes small enough to explain. A useful contribution includes the user-visible behavior, domain logic, representative fixtures, error cases, and documentation in one reviewable slice.

Run the shared checks before submitting changes:

```sh
scripts/verify.sh
scripts/verify.sh --msrv
```

The first command checks Rust formatting, workspace compilation, strict Clippy,
Rust tests, and the offline explorer's JavaScript tests. It requires Rust with
rustfmt/Clippy and Node.js 22 or newer. The second checks all Rust targets using
the minimum version declared in `Cargo.toml`; install that toolchain with
`rustup toolchain install "$(scripts/verify.sh --print-msrv)" --profile minimal`.
GitHub runs these same commands for pushes and pull requests. Keep the compiler
minimum and locked dependencies compatible; passing on a newer compiler alone
is insufficient.

The optional C++ accuracy corpus requires independently reviewed labels and
pinned repositories. The normal suite deliberately leaves that gate ignored
until those inputs are available.

Avoid introducing abstractions solely for hypothetical future languages or output formats.

Language-specific rules belong in their respective analyzer. Core is meant to be as generic as we can make it.

Graph UI integration and per-language offline files are documented in
[EXPLORER_ADAPTERS.md](EXPLORER_ADAPTERS.md).

## Architecture and maintenance review

Run `python3 scripts/check_architecture.py` to check the foundational core layers
and source-level dependency cycles. It is a conservative source scanner, not a
Rust semantic resolver. The normal verification entry point runs it along with
Rust checks, JavaScript syntax checks, pinned Prettier 3.6.2 formatting and Node
regressions. Node/npm and Python 3 are required; the first formatter run may
retrieve the pinned package from the npm registry.

Run `python3 scripts/audit.py --output /path/outside/repository` for a fresh release
build and a linked maintenance review. The output directory must be empty. Use
`--match` repeatedly for explicit metric scope; dependency and call graphs retain
repository scope, including tests/fixtures. `provenance.json` records the binary
hash, working-tree status, analyzer versions and scopes. Graph/source links point
to the ranked callable. The preset does not infer overall quality, churn or ERDs.

See [library architecture](LIBRARY_ARCHITECTURE.md) for extension contracts,
compatibility notes and intentionally retained language-specific behavior.

The verification script also compiles/runs the labeled Rust call corpus and checks
its public JSON evidence. Its output distinguishes wrong claims from abstentions;
inspect the recovery rate and individual cases even when the wrong-claim gate
passes. `scripts/audit.py` includes these results when auditing this repository.
