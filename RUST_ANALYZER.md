# Rust analysis

Rust is a built-in Codegraide analyzer. It uses Tree-sitter to read written Rust
source; it does not invoke the rust-analyzer language server, rustc, Cargo,
build scripts, or procedural macros.

## What you can use

| Feature | Rust behavior |
| --- | --- |
| `analyze` | Definitions, trait/extern function declarations, signatures, attributes, imports, written calls, physical spans, complexity and nesting |
| Review policy | Existing complexity thresholds, exceptions, rankings, review/gate JSON, and exit codes |
| `dependencies` | Cargo targets, inline modules, `mod name;`, `#[path = "file.rs"]`, nested `use` trees, aliases, local path dependencies and workspace-inherited path dependencies |
| Dependency exploration | Exact local paths/closures, fan counts, cycles and cycle explanations; terminal, JSON, Mermaid, DOT and offline HTML |
| `calls` | Lexical functions, recursion, associated functions, imported names and supported reexports; written receiver annotations and `self` produce inferred method links |
| Call exploration | Focus, direction/depth, exact/local/cycle filters, fan counts, recursion, architecture groups, source expansion and written control flow |
| `review-context` | Committed Rust source and Cargo manifests, before/after functions, callers/callees, supporting types, source retrieval and existing output limits |
| `comments` | Rust item documentation coverage, including `///`, `/** */` and literal `#[doc = "..."]` evidence |

These are the same command families used for C++. Language-specific semantics
are different: Cargo modules replace header search; traits and impl blocks
replace C++ class/overload rules. C++ compilation databases and C++20 header
units do not apply to Rust. Architecture grouping now lives in core and works
for every call language, while the C++ API retains a compatibility wrapper.

The new normalized symbol kinds are `enum`, `trait`, `union` and `type-alias`.
Impl methods keep their owner; trait implementations use `<Type as Trait>` so
unrelated implementations do not collapse into one function. Closures have
independent metric populations and stable source-position identities. Required
trait methods and foreign functions remain declaration-only; they are not
arbitrarily linked to implementations.

## Try it on Codegraide

Run these from the repository root. `cargo run` ensures you use the implementation
on your current branch instead of a previously installed binary.

```sh
# Read the analyzer's own functions and review rankings.
cargo run -- analyze crates/analyzers/rust/src

# Inspect normalized Rust facts and metric provenance.
cargo run -- analyze crates/analyzers/rust/src/syntax.rs --format json

# Explore this workspace's written module dependencies.
cargo run -- dependencies . --language rust --format html --output ../codegraide-rust-dependencies

# Inspect how repository analysis calls its helpers, with source attached.
cargo run -- calls . --language rust --focus codegraide_core::analysis::analyze_repository --direction callees --depth 2 --format html --include-source --output ../codegraide-rust-calls.html

# Obtain exact names before selecting another graph root.
cargo run -- calls . --language rust --format json

# Read documentation coverage for the Rust analyzer.
cargo run -- comments crates/analyzers/rust/src

# Demonstrate a review gate with deliberately strict thresholds.
cargo run -- analyze crates/analyzers/rust/src --complexity-review-at 5 --complexity-block-at 10 --gate --format gate

# Compare the last two committed revisions of this repository.
cargo run -- review-context . --base HEAD~1 --head HEAD --format json
```

The gate example can intentionally exit 2 (review) or 3 (blocked). Operational
errors exit 1. Review context reads commits, so it will not show uncommitted
changes on this branch. Use `--help` on each command for filters and limits.

## Counting rules

All measurements are per callable definition (function, method or closure).
Nested callable bodies do not add decisions or nesting to their parent.
Declarations without bodies have signatures but no callable measurements.
Input selection follows the ordinary inventory/match/ignore rules; generated
source is not automatically identified. Parser recovery and conditional
attributes inside a callable make complexity and nesting unavailable.

| ID (definition is ID + `-v1`) | Formula and unit |
| --- | --- |
| `rust-cyclomatic-complexity` | 1 plus written decision events; score |
| `rust-max-control-flow-nesting` | Maximum depth of if/loop/match constructs; levels, starting at zero |
| `rust-declaration-physical-lines` | Physical lines touched by the definition span; lines |
| `rust-body-physical-lines` | Physical lines touched by the body span; lines |
| `rust-declared-parameter-count` | Number of written parameter entries, including `self`; parameters |
| `rust-caller-parameter-count` | Declared entries excluding the implicit `self` receiver; parameters |

A decision is each `if` (including if-let and else-if), `while`, `for`,
let-else, non-wildcard match arm, match guard, `&&`, `||`, or `?`. A match arm's
alternative patterns count together. A plain wildcard arm, `else`, `match`
itself, unconditional `loop`, return, break, continue and await add no decisions.
This is a syntax-based definition; `?` represents residual propagation,
not merely Result errors. Else-if stays at its chain's nesting depth. Ordinary
blocks, unsafe/async blocks, let-else and match arms add no nesting level.

Aggregation uses the existing per-function rankings, distributions, maxima,
and coverage counts. No new repository-wide quality score is introduced.
A larger value can help select a function for review; it does not prove that
the function is bad or that a smaller function is correct.

Documentation uses `rust-documentation-coverage-v1`: documented items divided
by documented plus missing items. Unavailable evidence is reported separately.
The population contains extracted named definitions, including private and
nested items; closures and bodyless declarations are excluded. Files under
`tests/` and `benches/` are skipped unless `--include-tests` is supplied; inline
test modules remain in the file's population. File-level inner documentation
is not counted as documentation for every item. Mixed Python/Rust documentation
has partial aggregate status because the language populations differ; select
one language's paths before using a documentation threshold.

Provenance: `rust-tree-sitter` 0.1.0 pins `tree-sitter-rust` 0.24.0. Extraction
rules are `rust-symbols-v1`, `rust-imports-v1`, `rust-calls-v1` and
`rust-control-flow-v1`; project rules are `rust-module-resolution-v1`,
`rust-symbol-index-v1` and `rust-call-resolution-v1`. Fixtures and assertions
live in `crates/analyzers/rust/tests/`, with command and committed-source
regressions in `crates/cli/tests/`.

## Resolution limits

- The module graph contains written cfg alternatives. Conditional references
  are context-dependent, and exact-only traversals exclude them. No feature
  selection is inferred. Macro-generated modules, imports and calls are opaque.
- Local Cargo packages are discovered from manifests above selected source
  paths. Conventional targets and explicit target paths are supported. Cargo
  target-table dependencies, custom automatic-target switches, arbitrary
  workspace exclusions, registry source and build-script output are not modeled.
- Standard `std`, `core` and `alloc` paths are classified without inspecting
  installations. Other external dependencies remain unresolved; a name is not
  evidence that a package is installed. Malformed manifests fail explicitly.
- Shared files may have several target identities. Files without a written
  target/module context remain visible as `unlinked@path`, with a diagnostic.
- Calls through local variables, unknown receivers, callbacks, trait objects,
  glob imports and callable-local imports are not guessed. Written receiver
  types only yield inferred edges: autoderef, trait selection, generic
  substitution and privacy checking need compiler semantics. Global uniqueness
  alone never proves that a function is visible.
- Macro bodies do not contribute hidden decisions. Complexity is a measurement
  of written syntax, not expanded runtime behavior. Flow views show possible
  branches, early returns, short circuiting and await uncertainty, not traces.

The grammar and name-resolution rules follow the
[Tree-sitter Rust grammar](https://github.com/tree-sitter/tree-sitter-rust) and
[Rust Reference on use declarations](https://doc.rust-lang.org/reference/items/use-declarations.html).
