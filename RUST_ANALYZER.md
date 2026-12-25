# Rust analysis

Rust is a built-in Codegraide analyzer. It uses Tree-sitter to read written Rust
source; it does not invoke the rust-analyzer language server, rustc, Cargo,
build scripts, or procedural macros.

Current Cargo and module behavior is documented in [Rust Cargo and module resolution](RUST_MODULES.md).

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

Documentation uses `rust-documentation-coverage-v3`: documented items divided
by documented plus missing items. Unavailable evidence is reported separately.
The population contains extracted named definitions, including private and
nested items; closures and bodyless declarations are excluded. Files under
`tests/` and `benches/` are skipped unless `--include-tests` is supplied; inline
test modules remain in the file's population. File-level inner documentation
is not counted as documentation for every item. Mixed Python/Rust documentation
has partial aggregate status because the language populations differ; select
one language's paths before using a documentation threshold.

Provenance: `rust-tree-sitter` 0.13.0 pins `tree-sitter-rust` 0.24.0. Extraction
rules are `rust-symbols-v2`, `rust-imports-v2`, `rust-calls-v8` and
`rust-control-flow-v1`; project rules are `rust-module-resolution-v23`,
`rust-symbol-index-v2` and `rust-call-resolution-v60`. Fixtures and assertions
live in `crates/analyzers/rust/tests/`, with command and committed-source
regressions in `crates/cli/tests/`.

## Resolution limits

- The module graph contains written cfg alternatives. Conditional references
  are context-dependent, and exact-only traversals exclude them. No feature
  selection is inferred. Macro-generated modules, imports and calls are opaque.
- Local Cargo packages are discovered from manifests above selected source
  paths. Conventional/explicit targets and automatic-target switches are supported.
  Target-table dependencies retain conditional evidence; predicates are not evaluated.
  Arbitrary workspace exclusions, registry source and build-script output remain
  outside the modeled context. See [target and module rules](RUST_MODULES.md).
- Standard `std`, `core` and `alloc` paths are classified without inspecting
  installations. Other external dependencies remain unresolved; a name is not
  evidence that a package is installed. Malformed manifests fail explicitly.
- Shared files may have several target identities. Files without a written
  target/module context remain visible as `unlinked@path`, with a diagnostic.
- Unknown receivers, callbacks and trait-object dispatch remain incomplete.
  Scoped local imports, checked glob exports and supported receiver/associated
  calls use the evidence rules detailed below. Full autoderef, trait selection,
  generic substitution and privacy checking require compiler semantics. Global
  uniqueness alone never proves that a function is visible.
- Macro bodies do not contribute hidden decisions. Complexity is a measurement
  of written syntax, not expanded runtime behavior. Flow views show possible
  branches, early returns, short circuiting and await uncertainty, not traces.

The grammar and name-resolution rules follow the
[Tree-sitter Rust grammar](https://github.com/tree-sitter/tree-sitter-rust) and
[Rust Reference on use declarations](https://doc.rust-lang.org/reference/items/use-declarations.html).

## Audit hardening

Module resolution validates imported suffixes against written items and known
modules. Missing module declarations and unlinked glob imports remain unresolved;
an ancestor module alone is not proof of an imported item. Reexports without
validated target evidence also remain unresolved. The graph covers module
declarations and imports, not arbitrary qualified references in expressions.
Its cycles are written-reference cycles, not Cargo or runtime cycles.

Call resolution searches enclosing item scopes before the containing module.
Closures, unknown receivers, callbacks and macro-generated targets retain their
existing uncertainty. This is not compiler-grade name or type resolution.

Documentation v2 separates written `pub` items, implementation items and tests.
Bare `pub` records written intent, not effective visibility through all enclosing
modules or reexports; restricted visibility remains internal. Conventional test
paths, `tests` scopes, `#[test]` and written `cfg(test)` ancestors identify tests.
Inline test items are excluded from default coverage but remain in the separate
test population. `--include-tests` includes them in the denominator.

Review exception IDs come from the shared repository-qualified policy identity,
not Rust byte-offset IDs. See [library architecture](LIBRARY_ARCHITECTURE.md).

### Written binding scopes

Rust call extraction marks calls through local value bindings as dynamic rather
than inventing a function target. It follows prior let declarations, destructuring
patterns, function/closure parameters, captured closure bindings, for/match
patterns and successful if-let/while-let scopes (including preceding let-chain
operands). Initializers and else branches do not inherit the binding being
introduced. Renamed struct fields bind their pattern, not the field label.
The parser still does not validate capture legality or constant-pattern name
resolution; these syntax facts are not a substitute for Rust type checking.

`tests/fixtures/binding_scopes.rs` is a standalone compilable, executable
semantic fixture with nine labeled calls. Its runtime assertions independently
check the examples; analyzer integration checks all labeled outcomes. The
fixture is deliberately small and does not establish repository-wide accuracy.

### Named import chains

The call resolver follows explicit named imports and aliases, including chains
of reexports and associated methods on aliased types. Written chains lacking
complete module/visibility evidence yield inferred targets, never exact ones.
Multiple surviving targets remain ambiguous. Missing, cyclic, conditional or
build-dependent bindings block fallback to an unrelated same-named function.
Globs and callable-local imports remain outside this chain index.

Import expansion is an analyzer-private operation independent of callable
indexing. Each lookup visits at most 4096 paths and 32 links; repeated paths or
limits retain uncertainty. No grammar-specific representation is added to core.
The executable named_imports.rs fixture checks the same renamed-function and
aliased-associated-method examples with rustc and runtime assertions.

Named imports distinguish the resolved module from a same-named contained item
using the complete normalized path and module catalog, including renamed Cargo
dependencies. Importing `run::run` no longer loses the final item segment, while
importing the `run` module retains it as a module alias. Both forms have exact
target regressions; the local fixture also compiles and executes.

### Nominal constructors and Self

Enum variants have distinct `enum-variant` symbol identities and spans, parented
to their enum. They are not functions and receive no callable complexity score.
Tuple/named variant construction can resolve to that written variant, including
`Self::Variant` inside an enum implementation. Syntax analysis does not validate
argument types, shape, visibility or whether a unit variant was incorrectly called.

`Self` constructors use the enclosing written method owner; closures retain that
owner for Self-associated and self-receiver calls. Ordinary nested functions do
not inherit Self. In a trait default method, Self-associated calls remain unresolved
because an unknown implementor can override the written default. Receiver calls
retain inference rather than asserting runtime dispatch.

Documentation v3 includes variants; their written public intent follows the enum.
Consumers matching symbol kinds must accept `enum-variant`; shared JSON field
shapes are unchanged, while Rust symbol/index/documentation definitions identify
the expanded populations. This extends the public Rust SymbolKind enum and requires
updating exhaustive matches. The compiler/runtime-backed self_constructors.rs
fixture covers record/tuple/Self constructors, closure ownership, variant identity
and an overriding trait implementation.

### Written aliases and reference annotations

Rust type aliases reuse the shared `UsingReference` alias evidence already used
by C++. `rust-type-aliases-v3` retains the written target and qualified alias.
Plain module-scope nominal aliases and their chains supply inferred call targets.
Type/const-generic, conditional, associated and compound alias resolution
remains unsupported; incomplete/scope-dependent records block target guessing.
No generic substitution or constructor legality is implied.

Receiver annotations unwrap written reference nodes, retaining qualified type
paths through lifetimes and mutability. Generic type parameters block a hint to
a same-named concrete type. Explicit standard-library type paths can establish
an external boundary after local lookup; actual method existence and dispatch
still require compiler/type evidence. The executable type_aliases.rs fixture and
negative scope tests cover these distinctions.

### Labeled accuracy evidence

`scripts/audit_rust_accuracy.py --binary target/release/codegraide` compiles and
runs eight fixtures and checks 54 labeled call sites through the public call JSON
report. Claim agreement measures label agreement among exact/inferred/external
claims; recovery measures correctly recovered known-target labels. Dynamic cases
check abstention separately. Missing/duplicate evidence, compiler/runtime failures,
wrong targets and overstated certainty fail the run. Known-target abstentions
remain explicit coverage gaps, not successful target recovery.

The labels are agent-authored regressions, not independently approved accuracy
certification. Compiling/executing examples does not automatically prove every
static target label. Self-audits include the corpus report, source/binary hashes,
compiler version and command outputs. Absolute `::` call paths now retain their
external root. The corpus includes implicit prelude constructors and generic-name shadowing.


### Implicit prelude boundaries

`rust-source-context-v1` preserves file attributes in the shared owned
`file_attributes` fact and JSON field; inline module inner attributes join that
module's decorators. Other analyzers publish an empty list when unsupported.
This is an additive JSON field and a new field for Rust callers constructing
`AnalysisFacts` directly. No parser nodes or Rust-specific flags enter core.

The Rust resolver queries a private prelude index only after ordinary lookup
abstains. Linked crate contexts can classify Some/Ok/Err, Option/Result variants,
and selected inherent Vec/String/Box constructors as external boundaries.
Local items, aliases (including extern crate renames), named or wildcard imports, and generic parameters suppress
fallback. Callable-local imports suppress fallback within their captured lexical region;
missing region evidence still causes conservative callable-level suppression.
`no_implicit_prelude` applies through descendant modules; crate `no_std` suppresses
allocation-prelude names while keeping core variants. Conditional attributes that
could change the prelude suppress fallback pending build context. Unlinked files
have no assumed crate prelude. Explicit paths remain ordinary lookup inputs.
These rules follow the [Rust Reference on preludes](https://doc.rust-lang.org/reference/names/preludes.html).

Only the listed constructor subset is recognized; trait-based conversions,
autoderef, arbitrary standard methods and generic substitution are not inferred.
Boundary classification identifies external ownership, not compile validity.
Executable positive examples and separate syntax-only negative tests cover
shadowing, disabled contexts and source-context propagation without rereading files.


### Cargo dependency contexts

Manifest interpretation lives in private `cargo.rs`; it parses each supplied
manifest once and produces owned package/target/binding data. Module lookup
consumes that data without loading registry source or executing Cargo. Shared
path normalization is independent of both modules.

`rust-module-resolution-v5` separates normal, development and build dependencies.
Build scripts (including a configured package build path) have their own target
identity and use build dependencies. Development bindings are available for
integration-test/example/benchmark targets; uses from ordinary library/binary
targets remain context-dependent because test configuration is unknown.
Optional and platform-specific dependencies also remain context-dependent.
Workspace-inherited bindings retain the consumer's optional flag. Missing local
library targets and dependencies unavailable in the current target cannot borrow
unrelated repository identities, including during call-import expansion. Lexical
path normalization retains leading parent segments, so an outside dependency
cannot collapse onto an in-repository package with the same folder name.

These rules follow the [Cargo dependency reference](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html).
The analyzer does not evaluate features, target predicates, build scripts or
registry installation. Qualified expression paths without import evidence remain
a separate coverage limitation. Tests include deliberately invalid cross-scope
imports for abstention and an offline local-dependency project that compiles and
executes normal, development and build dependencies.


### Qualified calls and project namespaces

The shared resolver result now carries `ProjectNamespaceBinding` values: a source
module, available name, and dependency-resolution outcome. These are contextual
bindings, not synthetic written imports or dependency-graph edges. Existing Rust
callers constructing `ResolvedProjectDependencies` must supply the new
`namespace_bindings` field; analyzers without this capability return an empty list.
The shared type contains no Cargo, edition, parser or Rust path rules.

Rust module resolution supplies declared local-dependency bindings for modern
editions, including workspace-inherited editions and the package library made
available to its other targets. Qualified calls and written receiver-type paths
consult these bindings after lexical lookup. A local name blocks unrelated
namespace fallback even when its requested member does not exist. Absolute paths
query namespace evidence directly. Missing, inactive, optional and platform-bound
contexts cannot resolve merely because a matching crate name exists elsewhere
in the repository. Path dependencies must also match the declared package name.
The call resolver consumes saved evidence without rereading Cargo manifests.

Edition-2015 automatic dependency names are not assumed; explicit imports remain
separate written evidence. `no_implicit_prelude` suppresses implicit namespace
lookup in affected modules. These constraints follow the
[Rust extern-prelude rules](https://doc.rust-lang.org/reference/names/preludes.html#extern-prelude).
Full edition-specific path semantics, arbitrary registry boundaries and compiler
visibility/type validation remain incomplete. The positive local-Cargo fixture
compiles and executes renamed and absolute dependency calls plus an implicit
own-library call; separate negatives cover shadowing and unavailable bindings.


### Standard namespace availability

Implicit namespace fallback recognizes `core` and, when the crate has no
`no_std` attribute, `std`. `alloc` requires explicit import evidence. The same
checks apply to absolute paths in written receiver annotations; these cannot
bypass namespace availability by becoming ordinary lexical candidates.
Explicit written imports are resolved separately and remain usable under
`no_std` or a disabled implicit prelude. The executable `standard_namespaces.rs`
fixture covers explicit std/alloc imports, automatic core and a module-local
extern crate with `no_implicit_prelude`; syntax-only negatives cover unavailable
roots in direct and receiver calls. These follow the
[Rust extern-prelude rules](https://doc.rust-lang.org/reference/names/preludes.html#extern-prelude).

Candidate generation separates receiver annotations from lexical/namespace
lookup. Receiver candidates retain inferred certainty; this is still written
nominal evidence, without compiler dispatch or type validation. Full explicit
extern-crate absolute-path and import-context semantics remain incomplete.


### Lexical block visibility

`rust-scopes-v1` records lexical visibility regions as owned source spans in
`AnalysisFacts.lexical_scopes` and the additive per-file JSON `lexical_scopes`
field. Other analyzers currently return an empty list. Rust callers constructing
`AnalysisFacts` directly must supply the new field. The shared representation
contains no grammar nodes or Rust-specific scope flags.

The private visibility index borrows the completed symbol table and indexes the
smallest enclosing block for definitions and declarations. Candidate lookup
rejects out-of-scope items and selects the nearest visible region for repeated
qualified names. Same-scope duplicates remain ambiguous. Blocks cover their whole
region, so a written function item can be called before its declaration inside
that block; it cannot leak into later sibling code. Scope-aware name checks also
allow lookup to resume at an enclosing module once a block-local name is gone.

The executable block_scopes.rs fixture covers calls before, within, and after a
block and a later closure. A separate regression checks nested same-name items
by declaration location. This does not implement full block-local import/type
alias semantics, namespace separation, capture legality or compiler visibility.


Scope visibility also requires the same logical module identity, so Cargo targets
sharing source bytes do not share block-local definitions. Explicit binary targets
replace only the automatic binary for that path; a library or another explicit
target using the same source retains its own identity. Regression coverage checks
both target identities and rejection of cross-crate block-local lookup.


### Block-local imports

Local import lookup reuses normalized lexical regions and dependency outcomes.
The private index accepts completed files and resolver results, without parsing
or discovering a project. Named imports cover their full block, apply within
nested closures, and stop affecting calls after that block. Qualified module and
type aliases use the same normalized import-target expansion as module imports.
A nearer written item wins; same-region conflicts between an item and a named
import remain unresolved. Ordinary items take precedence over same-region globs.

Missing and conditional local bindings suppress unrelated outer-name fallback.
Local globs currently remain unresolved pending effective export visibility;
this avoids falsely selecting an outer function. Prelude-shadow checks now use
regions too, allowing Some/Vec/etc. fallback to resume after an import's block.
Multi-step local import chains and generic or compound local type aliases still
need further scope/substitution evidence. Receiver annotation origins are
covered below. No shared model or JSON shape changes
were needed for this iteration.

The executable local_imports.rs corpus covers before/inside/after lookup,
hoisting, closures, module/type aliases and prelude restoration. Separate
regressions check nearer items and explicit abstention for unknown, conditional
and glob bindings. These are scoped syntax-resolution claims, not compiler
validation of every import or namespace rule.


### Missing local scope evidence

A local import without a recorded lexical region is retained as uncertain
instead of being silently dropped. Its owning callable bounds where it may
apply, when owner evidence exists. This fallback cannot establish precedence or
restore an outer name after an unknown inner block; affected calls explicitly
report missing scope evidence. With no owner, lookup conservatively treats the
binding as potentially applicable within its source module. Prelude restoration
also requires sufficient owner/region evidence.

This policy covers independently constructed or incomplete normalized facts.
Tests remove lexical regions and import owners from otherwise analyzed input,
verify abstention, and verify that an unrelated callable still resolves normally
when an owner boundary is known. Complete analyzer output retains precise block
behavior. No shared-model, parser or JSON schema change is needed.

### Block-local type alias visibility

Block-local type aliases stay out of the module-wide import expansion table.
Their symbol regions suppress outer names only where visible, including calls
before the alias declaration and calls in nested closures. The outer type is
restored before and after the block.

Plain local aliases resolve associated calls from the alias declaration's
location and lexical owner, rather than the caller's location. Each link in a
local chain repeats declaration-site lookup, including named local imports.
CallLookup borrows completed lookup indexes; it owns no parser or project I/O.
Alias expansion is bounded to 32 links and successful local targets remain
inferred because compiler type validity is not established. Generic, conditional,
associated and compound alias targets remain unsupported. Receiver annotations
use the declaration-origin evidence described below.

Missing regions cannot establish a local alias target. Global expansion requires
verified module-only ancestors; missing or cyclic parent evidence remains an
uncertain binding. The executable type_aliases.rs corpus covers scope restoration,
hoisting, closures, chains, local imports and declaration-versus-call-site
shadowing. Separate negative tests check cycles, generic/conditional aliases and
missing regions. Definitions: rust-type-aliases-v3 and rust-call-resolution-v41.

### Receiver annotation origins

The shared CallReference now has an optional receiver_type_span: the source span
of written receiver type evidence in the call's file. Both analysis and call-graph
JSON retain it. This is an additive JSON field; Rust struct-literal consumers
must supply it (None when unavailable). Python and C++ currently emit None.
No grammar nodes or Rust-specific types enter the shared model.

Rust retains the annotation while extracting a visible binding. Type lookup uses
that annotation's span and enclosing callable, so function-body declarations do
not shadow parameter annotations and later inner blocks do not redirect an
outer binding's type. Local aliases and named imports use the same lookup path.
Targets remain inferred; trait dispatch and autoderef are not compiler-resolved.
Missing annotation-origin evidence explicitly remains unresolved. Unannotated
self lookup stays separate and derives its owner from the enclosing method.

The executable receiver_origins.rs fixture covers parameter, block-local, nested
shadow and local-alias annotations; direct tests also check the target definition
line to distinguish same-named methods and missing-origin abstention. Versions:
Rust descriptor0.7.0, rust-calls-v7 and rust-call-resolution-v41.

Path generation and target classification are separate CallLookup operations.
The classifier consumes expanded paths and their certainty; it does not choose
annotation locations or expand alias chains. This keeps added scope handling
out of the existing exact/inferred/ambiguous/unavailable classification rules.

### Missing local symbol regions

A symbol with a callable ancestor needs a lexical region before it can establish
a call target. When that region is absent, VisibleSymbols retains the name as a
possible shadow but marks the target's visibility uncertain. Classification
reports missing-scope evidence rather than choosing an exact or inferred local
target. Missing or cyclic parent chains also cannot prove module-level scope.
Unrelated module-level functions retain their ordinary resolution. This applies
to direct calls and to rewritten receiver-annotation lookups alike.

Tests remove lexical regions from otherwise complete facts and verify that a
parameter annotation cannot resolve to a body-local type, local calls abstain,
and an unrelated module call stays exact. This detects absent enclosing evidence;
it does not certify that an independently supplied list contains every inner
block. A partially omitted inner scope can still appear to have an outer region,
and needs a stronger completeness contract. Shared models and extracted facts
are unchanged; rust-call-resolution-v41 records this conservative policy.

### Written literal receiver types

Rust retains the explicit type path of a struct-literal initializer when a simple
local binding has no annotation, including a literal wrapped in references. The
existing receiver_type_hint/receiver_type_span facts carry the written name and
its origin; no new shared shape is required. Receiver lookup then follows the
same declaration-site path used for annotations, preserving local aliases and
preventing later inner type declarations from redirecting the target. Targets
remain inferred. Explicit annotations always take precedence, including cases
where their type is unsupported (for example trait-object coercions). Factory
calls, unit-value constructors, generic substitution and general expression
inference remain unsupported.

The production self-audit found candidate literal initializers including the
CallLookup used by Rust resolution itself. The compiled literal_receivers.rs
fixture checks direct, borrowed, shadowed and alias paths, with target definition
lines asserted separately. Negative extraction tests retain uncertainty for
trait-object annotations and factory return types. Provenance: rust-calls-v7 and
rust-call-resolution-v41.

### Lifetime-only receiver type arguments

Receiver evidence can retain a nominal type path when its written generic
arguments are exclusively lifetimes, including named, inferred and static
lifetimes under references. Lookup still uses the original evidence span and
produces inferred targets. Lifetimes constrain borrowing; this lookup does not
claim to verify those constraints. Type arguments, const arguments and mixed
lists remain unsupported rather than being erased into a potentially different
implementation. No shared-model or JSON shape change is needed.

Production annotations include VisibleSymbols<'_>, formatter types and many
Terminal<'_> aliases. Generic alias expansion remains a separate limitation, so
Terminal calls are not made precise by recognizing lifetime arguments alone.
The executable lifetime_receivers.rs fixture covers direct receivers, lifetime
aliases, chains and local aliases. Its concrete type-argument alias remains a
known target counted as missed recovery.
Negative tests verify type/const arguments do not supply an erased receiver hint.
Definitions: rust-calls-v7 and rust-call-resolution-v41.

### Lifetime alias targets

Alias declarations with exclusively lifetime parameters can supply nominal
lookup targets when their target path is plain or has only trailing lifetime
arguments. A restricted Rust-private normalizer derives that path without
changing UsingReference.target: the original spelling, arguments and source span
remain available in reports. Existing module-chain expansion and declaration-site
local lookup consume the normalized target with inferred certainty. Bounded
expansion still rejects cycles.

Type/const parameters and targets with type arguments remain unsupported. In
particular Terminal<'a> = Output<StdoutLock<'a>> needs implementation applicability
evidence beyond lifetime normalization. The corpus contains an analogous known
miss rather than counting that abstention as success. Complete lifetime alias
targets, local aliases and chains compile and execute; separate tests preserve
written targets and reject cyclic/type/const-generic claims. Ancestor generic
contexts remain conservative. Definitions: rust-type-aliases-v3 and
rust-call-resolution-v41; shared models and JSON shapes are unchanged.

### Written implementation ownership

Language-neutral TypeImplementation facts retain a written target, optional
interface, parameter declarations, constraints, completeness and source span.
Rust emits its impl declarations without dropping type arguments in this evidence;
Python/C++ currently provide empty lists. Analysis JSON includes per-file
type_implementations. This is additive JSON; Rust struct-literal consumers must
supply the new AnalysisFacts field. Parameter/constraint strings are written
evidence, not checked substitution or applicability.

VisibleSymbols retains the smallest enclosing implementation. Same-owner
preference requires a complete inherent implementation (no interface); trait
implementation ownership alone does not establish method lookup precedence.
For Self::method calls, a candidate explicitly declared in the same implementation
resolves the ambiguity introduced by erased generic owner names. This handles
separate Widget<u8> and Widget<u16> implementations without renaming stable symbol
selectors. If no same-implementation candidate exists, ordinary lookup continues;
missing implementation evidence preserves ambiguity. A compiled fixture checks
actual target definition lines as well as call labels. Extraction/JSON tests
retain generics and constraints, and a negative test removes implementation facts.

This establishes ownership only. General generic alias applicability, matching
across separate implementations and bound/trait solving remain incomplete.
Definitions: Rust descriptor0.8.0, rust-implementations-v1 and
rust-call-resolution-v41. Existing report schema versions are unchanged.

### Trait-context Self precedence

For associated Self::method calls inside a supported complete trait implementation,
lookup checks applicable written inherent methods before the current trait.
Implementation targets are expanded at their own declaration context, including
crate/self/super-qualified spelling. Matching uses visible type identity at the
implementation declaration as well as method visibility at the call. Unknown
aliases, unsupported generic applications, constraints, conditional evidence and
multiple candidates retain uncertainty instead of falling through to a guessed
trait method. Missing records for potential inherent methods also block guesses.

The executable trait_self_precedence.rs fixture proves inherent priority, trait
fallback and a crate-qualified implementation; direct tests verify actual target
definition lines. Missing-record and generic-applicability tests require
abstention. This does not implement general method receiver/autoderef precedence
or generic trait solving. Rust-call resolution is version24.

The private inherent module owns candidate checks over completed
facts and delegates argument compatibility to implementation_patterns; calls owns call-form routing and outcome classification. Pure namespace
expansion lives in paths. The architecture guard permits inherent to depend only
on imports, paths, scopes and implementation_patterns, with no parser or project-discovery dependency.
Implementation records are borrowed from completed facts, avoiding a duplicated
implementation-region table. Shared models and JSON shapes are unchanged.

### Initial self receiver precedence

Member calls through unannotated `self` use the same implementation candidate
boundary as associated Self paths, then select by the initial receiver type.
For a supported nominal trait implementation, an inherent candidate matching the
simple initial receiver (`self`, `&self`, or `&mut self`) takes precedence.
If its known simple receiver differs and the current trait method matches,
select the trait method. Results remain inferred. Unknown signatures, custom
receivers and later autoref/deref steps require more
evidence. This is not a general trait-selection or receiver-adjustment solver.

The compiler-executed `member_self_precedence.rs` fixture proves shared, mutable
and owned inherent targets, and a mixed-receiver trait target. By-value autoref
retains a positive label and counts as a missed target, not a successful dynamic
abstention. Negative checks remove either all signatures
or only inherent signatures; neither omission permits a guessed trait fallback.

The private receivers module selects between borrowed candidate symbols using
existing language-neutral signatures. It has no other Rust-module dependency,
no parser access and no I/O. Candidate discovery remains in inherent; calls
owns routing and outcome classification. Architecture checks enforce the new
boundary. Shared models and JSON are unchanged; rust-call-resolution-v41.


Captured unannotated `self` uses the unique enclosing method's written receiver
signature. The same lexical ownership walk supplies both associated Self paths
and the receiver source; it crosses closures but stops at ordinary function items.
Target visibility is still checked at the call site. The walk returns a borrowed
method record, so no duplicate signature or capture-type table is needed.
The executable fixture checks shared, mutable, moved and nested closure cases;
a negative regression removes enclosing method records. Unknown ownership and
missing signatures remain unresolved. This does not infer arbitrary captured
variable types, compiler capture layouts, closure trait implementations or later
receiver adjustments. See the [Rust capture rules](https://doc.rust-lang.org/reference/types/closure.html).

### Inherent candidate lookup cost

VisibleSymbols builds a method basename index once from completed project symbols.
Inherent lookup visits only same-name method candidates, preserving symbol order
and applying the existing implementation, alias and scope checks afterward. The
index borrows names from the symbol slice and stores indices; it does not clone
symbols or retain parser nodes. Initial construction visits all symbols once;
per-call name lookup uses a BTreeMap plus the matching candidate list. This removes
repeated all-symbol scans and suffix-string allocations. Same-name populations
can still be large, and overall project analysis includes other costs. Resolution
definitions and report shapes are unchanged by this optimization.

### Associated functions are not member receivers

Receiver selection distinguishes a known absent receiver from missing evidence.
An associated function with no parameters, or with a written first parameter other
than `self`, does not compete at the initial receiver type. A matching current-trait
method may therefore be selected. The private Receiver enum represents value,
shared, mutable and absent receivers; unavailable/unsupported evidence remains
None. Missing signatures or parameter names must not be interpreted as absence.

The executable member fixture covers both an empty parameter list and an ordinary
`&Self` parameter. A negative regression removes that parameter's name. Shared
models and symbol kinds remain unchanged: the broad Method symbol category still
contains associated functions, while Rust's receiver policy decides eligibility.
Resolution definition: rust-call-resolution-v41. This does not extend autoref,
custom receiver types or general trait applicability.

### Source-location evidence ownership

VisibleSymbols keeps lexical region, uncertainty and implementation evidence in
one file/byte-offset index. File paths are borrowed from completed FileAnalysis
records; source queries use borrowed paths rather than allocating PathBuf keys.
Locations without any stored evidence do not allocate symbol entries. Repeated
locations accumulate evidence as before: absent later facts do not erase earlier
regions/implementations, and uncertainty is retained. All existing visibility and
applicability checks remain in place. This private ownership refactor changes no
shared models, report shapes or resolution definitions.


### Parameter-only implementation applicability

Self lookup accepts complete nominal targets built from ordinary bare type
parameters, including repeated and reordered arguments. The pure private
implementation_patterns module compares the candidate's parameter relationships
against the source's written arguments after nominal identity is established.
Each candidate parameter must bind consistently to one source parameter. Source
parameters remain distinct in the generic body even when later instantiated with
equal types. A contradiction excludes that inherent candidate and allows trait
fallback; unavailable evidence remains a barrier to selection.

When a candidate omits trailing arguments, a source parameter absent from the
supplied prefix proves that candidate cannot cover the generic source body.
Defaults depend on preceding arguments and cannot introduce that independent
parameter. Repeated source parameters and omitted source arguments still require
the declaration's defaults; argument counts alone do not establish applicability.
See the [Rust compiler's default-order rule](https://doc.rust-lang.org/error_codes/E0128.html).
For example, a general Pair<A,B> candidate applies to a Pair<T,T> source despite
having a different number of declared parameters. Bare parameters retain implicit
Sized bounds. Bounds, where clauses, lifetime/const parameters, concrete/compound
arguments and conditional evidence still need stronger applicability analysis.
Written implementation targets remain unchanged.

The compiler-executed parameter_implementations.rs fixture checks normal,
reordered and repeated arguments, a general candidate on a repeated source, and
trait fallback when source parameters cannot satisfy a repeated candidate. The
latter runs with both equal and different concrete instantiations. Definition-line
assertions check actual targets, including independent omitted arguments. Two
additional compiler/runtime controls have identical written parameter relationships
but different declaration defaults (U=T versus U=()). They select different
methods; declaration evidence now distinguishes them during applicability checks.

Concrete alias applications supply a separate applicability context. Broader
argument forms still need Sized/default/bound checks. Argument matching depends
only on shared written implementation facts and private paths helpers; it has no
parser, scope, import or project-discovery access. Candidate discovery and receiver
selection remain separate. Architecture guards enforce this boundary. Shared
models/JSON are unchanged; resolution definition rust-call-resolution-v41.


### Concrete aliases with reference arguments

A complete module/local alias whose target is a nominal constructor applied only
to explicitly written references can supply a Sized-argument context. The current
recognizer accepts one reference layer, optional lifetime/mutability and a plain
nominal referent per argument. It retains the full original UsingReference target;
no global substitution erases the arguments. Reference types are Sized regardless
of their referents ([Rust Reference](https://doc.rust-lang.org/reference/dynamically-sized-types.html)).

Alias lookup resolves the constructor at the alias declaration, then asks inherent
candidate discovery to apply the supplied context. Only unconstrained bare type
parameters used once each, with matching argument count, establish applicability.
Bounds, repeated parameters, omitted defaults and other argument forms remain
unknown. The applicability context is independent of source implementation records;
imports record aliases but do not perform method selection.

Qualified alias calls remain inferred. Member calls additionally require a matching
initial reference receiver from the originating callable's written parameter
annotation. Private rewritten calls retain that origin evidence; shared call facts
and JSON are unchanged. Missing annotations, local initializer origins without
parameter evidence, nested references, receiver adjustments and alias chains that
lose this context remain uncertain. Alias declarations start lexical lookup in
their containing scope, never as fictitious namespaces of their own.

The original Wrapped<&u8> regression now resolves. The executable reference_aliases.rs
fixture covers shared/mutable/qualified calls and positively labeled bound and
competing-receiver misses; a negative test removes parameter signatures. The
production Output<StdoutLock> alias remains unsupported and needs stronger argument
and Write-bound evidence. Definitions: rust-call-resolution-v41; other definitions
and public model/report shapes unchanged. type_applications depends only on paths;
receiver selection, applicability and candidate discovery remain separate.

Nominal local aliases and applied aliases share one typed AliasBinding registry.
Alias lookup selects the visible declaration once, then dispatches through that
binding. Candidate selection, nominal alias expansion and applied alias resolution
are separate steps; the resolver does not probe parallel alias tables.


Alias evidence is compared at each file/byte location before deriving nominal
or reference-argument summaries. Conflicting or incomplete records make that
alias unresolved regardless of input order; identical repeated records remain
idempotent. Comparison retains the full written target and span, so reduced
application summaries cannot hide conflicting arguments. Module-owned aliases
also block unchecked import expansion. This validation consumes owned analysis
facts without requiring the bundled parser; no shared-model or JSON changes
are needed. Resolution definition: rust-call-resolution-v41.


Import expansion preserves module-owned reference-argument aliases as typed
application boundaries. A unique expanded path returns to alias lookup, which
checks the declaration's full evidence and implementation applicability. This
covers module and block import renames without substituting generic arguments
inside the import index. Conflicting/incomplete declarations still abstain;
multiple expanded candidates are not selected arbitrarily. Shared contracts
are unchanged; rust-call-resolution-v41 records the new resolution behavior.


Expanded import sets containing both an alias path and competing paths remain
unresolved. Ordinary callable classification must not discard the alias and
select a remaining nominal method. This includes module and block bindings and
is tested with conflicting owned import facts in both orders. Single-path alias
lookup borrows its written path directly; direct and imported paths share the
same declaration lookup. Shared models and JSON are unchanged; resolution v34.


Import candidate completeness is tracked independently of inferred target
certainty. Conditional/ambiguous imports without enumerated targets, empty
alias expansions and bounded/cyclic expansion failures retain incompleteness
when candidate sets merge. Both typed alias dispatch and ordinary callable
classification abstain on incomplete sets, even if one candidate survives.
Module and block bindings preserve this evidence in either input order. This
private policy uses the existing shared facts and report outcomes; resolution
rust-call-resolution-v41, with no public model changes.


Target classification separates Rust candidate selection from outcome assembly.
Visibility checks and same-implementation Self precedence operate on borrowed
symbols. The outcome helper receives only selected symbols and certainty;
it has no parser, import or scope-index access. Symbols are cloned when retained
in an outcome, after filtering and deduplication. This private ownership and
responsibility refactor preserves resolution definition rust-call-resolution-v41.


Import traversal distinguishes active recursion from completed paths. Reaching
an active path preserves cycle uncertainty; reaching a completed path reuses
its contribution to the shared result. Converging paths therefore do not lose
completeness merely because they share a destination. Depth and unique-path
limits remain bounded, and earlier missing evidence stays incomplete. This is
a private traversal change; resolution rust-call-resolution-v41.


Owned-self method lookup now searches the value receiver followed by a shared
borrow; a written `mut self` also permits the mutable-borrow step. At each step,
inherent methods precede the current trait candidate. Unknown signatures stop
selection before later steps. This ordering follows the [Rust Reference method
lookup rules](https://doc.rust-lang.org/reference/expressions/method-call-expr.html)
and is checked by executable shared/mutable autoref fixtures. Reference receivers
still use their initial type; arbitrary dereferencing and alias receiver
adjustment require more evidence. The private receiver selector consumes shared
signatures only. Resolution rust-call-resolution-v41; shared models unchanged.


Owned-self automatic borrowing is also covered inside closures, including a
shared capture and a mutable move capture. Compiler/runtime fixtures verify the
selected definitions. Removing the enclosing method or its written mutability
prevents these claims. These regressions expand evidence for the existing v37
policy; they do not add closure capture analysis to the shared model.


Receiver parameter provenance is retained independently of recursive alias
lookup scope. An immutable derived lookup borrows the originating callable;
local alias chains can then change their declaration context without losing
the original annotation. Applied-alias receiver checks use that retained owner.
Missing parameter signatures still abstain. The executable alias_receiver_origins
fixture checks a two-link local alias chain; shared facts and JSON are unchanged.
Resolution rust-call-resolution-v41.


Inherent candidate discovery checks nominal target identity, generic applicability,
implementation-declaration identity and call-site visibility separately. Private
identity helpers preserve the existing conservative outcomes; they do not infer
trait visibility or broaden applicability. This separation is groundwork for
comparing additional candidate kinds without duplicating identity rules.
Resolution remains rust-call-resolution-v41.


Project namespace bindings accumulate evidence per source module and name.
Identical exact records are idempotent; distinct exact targets remain competing
candidates. Unresolved records retain incompleteness even alongside an exact
target, regardless of record order. Namespace lookup therefore cannot silently
choose the last supplied target. Owned-facts regressions cover both ordinary
and leading-`::` dependency calls. Shared models are unchanged; resolution v39.


Applied reference-argument aliases can select visible trait implementations when
no inherent method exists or its known initial receiver does not match. Candidate
discovery shares nominal identity, applicability and declaration checks across
inherent/trait methods. Trait identity is resolved at its implementation; trait
availability is checked at the original member-call site using ordinary names
and module/block imports, including renames. Missing or conditional imports and
unknown inherent receiver signatures block claims. Multiple eligible traits
remain ambiguous. Generic/conditional applicability still requires evidence;
this is not general trait solving or arbitrary autoderef.

Private names.rs owns written-name paths, expansion and local-import precedence;
trait_visibility.rs consumes that lookup without callable dispatch. Architecture
guards enforce those boundaries. Receiver provenance retains parameter owner,
call owner and original call separately from alias declaration lookup. The new
caller_trait_aliases fixture executes module, block and trait-only cases. The
previous reference_aliases receiver miss is recovered. Shared models and JSON
are unchanged; resolution rust-call-resolution-v41.

The former inherent.rs module is now method_candidates.rs, reflecting shared
inherent and trait implementation discovery; its dependency guard is retained.


Trait identity lookup checks uniqueness of the expanded path set before dropping
paths without local symbols. A known trait plus an unknown competing import
cannot establish availability. Both module and block imports preserve these
alternatives in either evidence order. Resolution rust-call-resolution-v41;
shared models and JSON remain unchanged.

Trait availability checks the direct name before collecting import rename candidates.
When that name is already available, import-name collection is unnecessary.


Trait rename candidates are enumerated from the caller's module bindings and
same-file local imports whose region can contain the call. Unknown local regions
remain candidates for the existing uncertainty checks. Name enumeration does
not itself prove visibility; lookup still applies precedence and completeness.
The module index uses an ordered prefix range, avoiding unrelated module scans.
This private search refinement preserves resolution definition v41.


### Independent parameters in omitted positions

Resolution v42 excludes a parameter-only candidate that omits an independent
source argument, allowing the existing trait fallback. The proof lives in
implementation_patterns and reads only owned implementation facts. It does not
substitute defaults or add Rust syntax to shared models. Repeated omitted source
parameters remain unknown; compiler/runtime controls distinguish matching and
constant defaults, including a concrete instantiation that happens to match.


### Conflicting implementation evidence

The scope index requires agreement among nearest enclosing implementation facts.
Identical duplicates are harmless; differing completeness, targets, parameters or
interfaces at the same enclosing extent cannot establish a method owner. Conflict
is retained across repeated declaration locations, and blocks target selection.
An absent record remains distinct from a contradictory record. This check reads
borrowed owned facts and has no grammar dependency. Resolution v43; shared models
and JSON shapes are unchanged. Regression cases exercise both insertion orders.


### Written generic declarations

Rust descriptor0.9.0 and rust-generic-declarations-v1 emit ordered generic
parameter evidence for types, aliases, traits and functions, including declaration-only
methods. AnalysisFacts.generic_declarations and the additive per-file JSON field
retain each declaration's exact span, constraints and completeness. Each parameter
retains its semantic kind (type/value/lifetime/unknown), name, full written spelling,
value type, bounds, default and source span. Defaults are written evidence, not
resolved types; parameter order is significant. A missing record does not prove
that a declaration has no generic parameters.

The shared types contain no Rust grammar nodes or evaluation rules. Other analyzers
currently leave this evidence empty. Rust conditional declarations and unsupported
parameter syntax cannot provide complete evidence. Comments do not create extra
parameters. Exact declaration spans support both symbols and declaration-only
records without introducing a second identity scheme.

Rust callers using exhaustive AnalysisFacts struct literals must supply the new
field; Default-based constructors continue to work. JSON addition follows the
existing evidence-field policy and keeps the report schema version. Call resolution
v43 is unchanged in this extraction step: applying defaults and proving bounds
still require separate identity and applicability work.


### Applying ordered type defaults

Resolution v44 uses generic declaration facts associated with the resolved nominal
type's exact file and span. Identical facts are idempotent; contradictory, incomplete
or mismatched declaration records cannot supply defaults. Scope lookup indexes this
evidence once. Candidate discovery establishes nominal identity, then passes the
record to implementation_patterns without introducing parser or import dependencies
there.

For differing written argument counts, applicability expands omitted trailing bare
type parameters using preceding parameters or the intrinsic unit type (). Chained
defaults are evaluated in declaration order for both source and candidate. Expanded
candidate parameters must bind consistently to source arguments; a fixed unit cannot
cover an independent generic source parameter. Named/compound defaults, lifetime or
value parameters, explicit bounds and where constraints still require stronger
analysis. The earlier independent-parameter exclusion remains available without a
declaration record.

Compiler/runtime controls cover matching versus constant defaults, a defaulted source,
chained defaults and a fully defaulted source. Owned-facts regressions remove, mark
incomplete, contradict, move, or replace declaration evidence with unsupported forms
and require abstention in both evidence orders. Shared models and JSON are unchanged.


### Reference properties and the prelude Copy bound

Resolution v45 preserves shared versus mutable reference arguments in private type
applications. Applicability can validate a single Copy bound per parameter only when
trait visibility proves it is the unshadowed implicit prelude trait at the implementation
declaration. Disabled preludes, local items, named imports and module/block wildcard
imports prevent that proof. Explicit/renamed standard traits and custom trait solving
remain future work; a trait merely spelled Copy is not assumed to be standard.

The [standard Copy contract](https://doc.rust-lang.org/std/marker/trait.Copy.html)
permits shared references independently of their referent and excludes mutable
references. A verified Copy bound excludes a candidate with a mutable argument,
allowing an applicable visible trait fallback. Other bounds, repeated parameters,
where clauses, omitted arguments and nonreference applications remain conservative
in this reference-specific path. Generic-source default matching is unchanged.

Candidate Search now has explicit context fields instead of growing positional
argument lists. The pure implementation matcher receives a bound-identity callback;
it imports no visibility, scope, prelude or project machinery. Trait visibility owns
the proof, and ImportIndex retains module wildcard uncertainty. Shared models and
JSON are unchanged. Compiler/runtime controls distinguish shared, mutable and
custom Copy cases; the custom-trait case remains a positive abstention. The original
reference-alias Copy miss now resolves.


### Qualified and renamed standard trait identity

Resolution v46 recognizes std::marker::Copy and core::marker::Copy through the
shared written-name and import expansion policy, including module/block renames
and absolute extern-prelude paths. The same expansion helper serves local trait
identity and standard identity. A standard identity requires complete, checked,
unique expansion to an accepted canonical path; a nearer local symbol blocks it.
Relative paths remain conservative in a module with wildcard imports. Absolute
paths use namespace evidence and can bypass a local module named std.

The matcher still requests identity through its callback and contains no name
lookup. Compiler/runtime controls distinguish the standard namespace from a
local std::marker::Copy trait and test module/block renames. Conflicting or
conditional rename facts in either order require abstention. A custom trait is
still not solved by its spelling. Shared contracts and JSON remain unchanged.


### Named writer applications

Resolution v47 recognizes the production Terminal = Output<io::StdoutLock<'a>>
shape. Private TypeApplication retains reference kinds and nominal arguments with
written lifetime arguments; nested lifetime-list commas do not split the enclosing
application. Non-lifetime generic arguments and compound types remain unsupported.
Nominal alias-path recognition reuses this syntax recognizer.

Canonical-name lookup is now owned by names::Lookup and shared by type properties
and trait visibility. type_properties establishes Sized and known trait properties
at the alias declaration. The documented standard StdoutLock<'a> is Sized and
implements [std::io::Write](https://doc.rust-lang.org/std/io/struct.StdoutLock.html).
Its Copy status is left unknown. References retain their previous Sized/Copy evidence;
their Write status remains unknown. Unrecognized named arguments do not receive
these facts. Exactly one written lifetime argument is required for StdoutLock.

The pure matcher receives argument properties and a standard-bound identity callback.
An unknown property is distinct from a disproved bound. Candidate lookup still owns
nominal identity, and receiver selection is unchanged. Properties are computed once
per alias resolution and reused for inherent/trait candidates. This is a bounded
standard-library contract, not arbitrary external type checking.

Compiler/runtime controls cover member and qualified calls, a renamed writer argument
and alias construction. Independent conditional/conflicting evidence for the argument
namespace, renamed type, and Write bound blocks only affected sites. Shared models
and JSON shapes are unchanged; architecture guards cover the separate type-properties
module without allowing lookup machinery into implementation_patterns.


### Prelude type receivers and generic shadowing

Resolution v48 recognizes written String receiver types as standard-library
boundaries when lexical/import and generic-parameter evidence leaves the prelude
identity unshadowed. names::PreludeType is a deferred lookup candidate; PreludeIndex
supplies the canonical type path only with the ordinary standard prelude enabled.
Module and block wildcard uncertainty prevents fallback. This adds external boundary
classification, not compiler-checked method definitions.

Generic parameters are not ordinary symbols. VisibleSymbols now consults owned
generic-declaration and implementation evidence before prelude type fallback,
including raw identifier names. Missing parameter names, conflicting facts and
incomplete enclosing evidence cannot establish an unshadowed prelude identity.
Enclosing generic uncertainty is retained conservatively. The same guard protects
constructor boundary fallback: r#String must not be mistaken for standard String.

The compiler/runtime fixture distinguishes ordinary String, unrelated generic
parameters, generic String/r#String receivers and constructors, and a local concrete
String type. Baseline scoring exposed a false external claim for the raw generic
constructor; the regression now abstains. Negative checks cover missing generic
facts, disabled/no_std preludes and wildcard imports. Shared model/JSON unchanged.


### Written declaration visibility

Descriptor 0.10.0 and rust-visibility-v1 preserve declaration_visibility records
independently of documentation collection. Each record carries the exact declaration
span, completeness, and public, restricted, inherited or unknown written access.
Restrictions retain their source spelling (for example pub(crate) or pub(in crate::parent)).
Conditional ancestors and recovered declarations make evidence incomplete.

These are language-neutral owned facts, not effective export visibility. An absent
record means unavailable evidence; inherited access requires language and enclosing
context. Rust trait members and enum variants illustrate why inherited does not
mean private. Existing Python/C++ analyzers leave this evidence unavailable.
The additive JSON field mirrors these records with kind and optional restriction.
Exhaustive AnalysisFacts literals must provide the new field; Default remains usable.
Wildcard re-export resolution is still conservative pending an access-aware export
index; this addition alone does not recover calls or change resolution v48.


### Access-aware module glob lookup

Resolution v49 adds private exports lookup over owned visibility, symbols and
resolved module/import evidence. It follows module glob chains and named re-exports,
keeps local items and named imports ahead of globs, and checks access at each hop.
Restricted scope spellings are interpreted only when they identify an ancestor.
Missing or conflicting visibility, conditional modules/imports, unavailable source,
module-scope preprocessing uncertainty, unresolved routes and cycles retain incomplete
results. Distinct targets remain ambiguous; identical converging targets deduplicate.
The traversal is bounded to 32 levels. Module wildcard uncertainty remains in prelude
lookup; this does not establish arbitrary glob absence or compiler equivalence.

Export lookup is separate from import path normalization and callable selection.
The shared visibility/report contracts do not acquire Rust access rules. Named
imports previously marked unchecked are promoted only when export lookup supplies
complete targets. Restricted/unknown access is never inferred from documentation.
Enum glob imports, namespace-specific shadowing, macro-generated exports and external
package source are not evaluated. Conservative abstention is retained for unsupported
cases. Rules: https://doc.rust-lang.org/reference/items/use-declarations.html and
https://doc.rust-lang.org/reference/visibility-and-privacy.html.

Export-derived paths retain an independent inferred flag through namespace and
candidate expansion. Checked visibility is not exact-resolution provenance;
existing inferred named-import chains must not become exact merely because their
export identity was established. The labeled audit caught this distinction during
implementation, and the original certainty regressions remain enforced.


### Bounded export traversal

Resolution v50 gives each export query a 4096-step budget for lookup, entry and
target expansion, alongside the existing depth32 guard. Exhaustion preserves any
known targets but marks the result incomplete, so a partial target set cannot
prove uniqueness. Complete answers are memoized by module, member and viewing
module for that query only. Incomplete answers depend on cycles or budget state
and are not memoized. No cross-analysis cache can outlive its source evidence.

Export construction separates source evidence collection from normalized import
collection. Traversal orchestration separates cycle/cache/budget policy from access
and candidate collection. Tests exercise a 20-level converging graph, different
viewers in both orders, empty and partial budget exhaustion, and recovery after
replenishing a test budget. Existing compiler/runtime ambiguity and cycle controls
remain required. These limits do not claim constant total runtime or include
source-index construction and map/string operations.


### Conflicting lexical region evidence

Resolution v51 distinguishes absent, known and conflicting lexical regions in
private scope indexing. Equal-width nearest regions must agree on the full span;
identical repeats remain idempotent. Cross-location merges retain conflicts even
when later records repeat a known region or omit evidence. Conflicting candidates
stay in consideration rather than being discarded by a guessed scope rank.

Local-item precedence now returns explicit uncertainty when candidate scope is
unknown, preventing a named import from winning merely because a conflicting item
lost its region. Shared source facts and report fields are unchanged. Controls
cover local calls, item-versus-import precedence, byte-region and position conflicts,
input-order reversal, and persistent merges. Reinstating the previous first-region
selection rule reproduces an Exact claim from contradictory scope evidence; the
regression requires abstention. This is an evidence-consistency safeguard, not a
new compiler/runtime target label.


### Qualified trait-associated calls

Resolution v52 adds a private associated-call selector after ordinary target lookup
fails. It resolves a unique checked nominal type, preserves inherent precedence,
and asks the existing implementation matcher for applicable trait methods. Caller
trait availability, complete declaration evidence and a receiver-free signature
are required. Selected written methods remain inferred; multiple available targets
remain ambiguous. Generic application and unknown inherent evidence cannot be
bypassed. Explicit receiver arguments, arbitrary inferred types, macro-generated
methods and standard-library method bodies are not synthesized.

Trait identity now distinguishes local trait symbols from recognized standard
Default identity. Qualified std/core paths and named renames reuse canonical name
proof; implicit Default requires enabled prelude, no shadowing and no wildcard or
generic-name uncertainty. Local traits remain distinct even when named Default.
This identity change supplies no built-in implementation: the selected callable
must exist in the analyzed source. Local trait declarations and newly selected
nominal types/methods require complete exact-span declaration evidence; missing,
conditional or conflicting records cannot establish this proof. Shared report
contracts are unchanged, and candidate selection returns indices to avoid coupling
temporary call-context borrows to stored symbols.

Cargo-backed named re-exports can use a unique checked namespace binding when a
written route was previously unresolved. Module/local declaration and named-import
shadowing take precedence. Export lookup still proves the member; namespace identity
alone never synthesizes a method. Missing/conflicting namespace bindings and local
same-name declarations block this upgrade. A renamed path-dependency regression
covers these cases in both evidence orders.


### Inline ownership in unlinked source files

Module resolver0.6.0/rust-module-resolution-v6 registers written inline modules
through the same helper for Cargo-linked and unlinked source files. Nested imports
therefore keep their owning module instead of falling back to the unlinked file
root. Registration records source ownership only; it does not establish a Cargo
crate root, external module linkage, feature activation or an implicit prelude.
Unchecked unlinked export routes cannot acquire checked status merely because an
inline module is now registered. Call resolution provenance advances to v53.

A paired regression uses associated_traits.rs as both a Cargo binary and loose.rs.
It checks nested import ownership, inline unit registration, local-trait selection
without leaking a renamed nested import into the root, and retained uncertainty
for implicit Default in the unlinked copy. The previous implementation fails the
ownership assertion and the repository audit reported a spurious ambiguity at
Value::make. Shared models and parser boundaries are unchanged.


### Ordered nominal evidence for associated calls

Resolution v54 separates nominal method-path discovery from trait applicability
and selection. A checked missing prefix or empty complete path group may continue
to the next scope. Incomplete, unchecked or competing paths stop lookup; so do
ambiguous nominal symbols and unavailable/non-type declaration evidence. Such
uncertainty must not be skipped to select a later convenient target.

The direct helper contract regression builds real parsed symbols and supplies an
ordered expanded-path sequence. The prior audited candidates function accepts a
later target after incomplete evidence; the fixed helper rejects it. Controls
cover empty/proven misses, competing paths, conditional and duplicate declarations,
and non-type names. This demonstrates a helper-level contract defect, not a claimed
production false target; full corpus and production comparisons are still required.
Production dependencies stay limited to scope, import, applicability, receiver and
trait lookup. The architecture guard excludes the test-only context-building code.


### Qualified prelude type boundaries

Resolution v55 lets qualified calls reuse prelude type identity, previously used
only for typed receiver rewrites. The existing standard String mapping therefore
classifies String::from and String::from_utf8 as external boundaries without adding
a per-method catalog. This identifies the owning external type, not method existence,
applicability or return type. No receiver inference is added.

Lexical items/imports and generic parameters (including raw identifiers) retain
precedence. no_std, no_implicit_prelude, unlinked context and wildcard/conditional
import uncertainty prevent implicit String identity. Explicit local String methods
still resolve locally. Established constructor labels remain canonical when the
expanded target agrees with the existing constructor boundary and no receiver rewrite
is involved. Compiler/runtime controls cover two standard calls, two generic shadows
and a local type; context controls check disabled/prelude/shadow uncertainty and
canonical String::new/with_capacity labels. Shared models are unchanged.

Qualified prelude vector boundaries reuse the same type identity path as String. `Vec::from` and written generic forms such as `Vec::<(String, String)>::new` identify external `alloc::vec::Vec` paths when prelude and shadowing evidence allow it. Written generic arguments are retained; this does not resolve argument types, prove method applicability, or infer returned receiver types. Generic/local/imported Vec shadows, disabled preludes, no_std, wildcards and unlinked contexts retain conservative handling.

Project symbol indexing lives in private `symbol_index`, separate from call dispatch. It consumes normalized facts and module ownership, preserves independent declarations/definitions and duplicate ordinals, and provides source-symbol lookup. Lexical context comes from the indexed symbol's existing module field rather than a second context map. The index has no parser, import-expansion or candidate-selection dependency.

## Cargo and module resolution reference

See [Rust Cargo and module resolution](RUST_MODULES.md) for current target
selection, source-directory rules, attribute interpretation, conflict handling,
implementation boundaries and verification evidence.

## Inherent implementations outside the type module

Call resolution v57 searches checked inherent implementation evidence after a
qualified associated path has no direct target, before searching traits. A type
can be imported under an alias or written as a qualified path at its impl.
The selected method retains its lexical source identity; import expansion and
nominal matching remain in Rust semantic resolution, outside the shared model
and syntax index. New fallback results are inferred.

The fallback requires unique nominal identity, applicable nongeneric arguments,
complete method/implementation evidence and a static receiver signature. Missing,
conditional or competing evidence does not permit a trait fallback. This step
does not add receiver dispatch for implementations in separate modules. The
compiler-executed separate_implementations fixture covers five associated calls,
aliases, a same-named unrelated type and a qualified implementation target;
additional integration controls remove evidence or introduce competition.

## Borrowed receivers across implementation modules

Call resolution v58 extends the v57 fallback to the initial receiver step of
explicit shared/mutable parameter borrows and borrowed `self`. Receiver spelling
and its source span must agree; method declarations and nominal implementation
identity must be complete. Generic `self` uses its owning implementation's
argument relationships rather than assuming erased parameters are concrete.
An applicable inherent method at the initial receiver step precedes traits at
that same step. Mismatched receivers, missing or competing evidence remain
unresolved; this fallback does not skip to a later borrowing/dereference step.

The six labeled borrowed_implementations cases compile and execute with rustc,
covering aliases, shared/mutable parameters, shared/mutable self and generic self.
A runtime control verifies a trait-selected call when the inherent receiver does
not match; the analyzer abstains there. Missing implementation, declaration or
signature evidence and competing candidates have separate integration controls.
Owned receivers still require additional origin and adjustment evidence. The
review policy's local `policy.validate()` and by-value parameter call
`policy.complexity_decision` remain separate gaps from borrowed `self.exception_for`.

## Owned parameter receiver ordering

Call resolution v59 derives value then shared-borrow steps from an explicit
owned parameter spelling. Owned self reuses the existing self receiver steps.
Candidates are ordered by receiver step, then inherent before trait at a tie.
Trait availability uses the original call site, including closure-local imports,
while nominal type lookup stays at the receiver annotation's origin. Unknown
implementation identity, applicability or receiver signatures stop selection.
Method spelling cannot rule out a missing implementation because its target
may be an alias or a qualified type. A checked different nominal identity can
exclude such a method; trait declarations legitimately lack implementation
evidence. An available earlier default trait method also prevents a later
inherent claim until default implementation applicability is modeled.

Seven compiler/runtime fixture labels cover owned parameters, aliases, self,
earlier value-taking traits, local/closure imports, inherent ties and unavailable
traits. Negative controls prevent missing earlier trait evidence from selecting a
later inherent method. The three cross-module fixture tests now share their
compiler/runtime and labeled-target checker. Mutable borrowing of ordinary owned
parameters and locally constructed receiver origins remain outside this fallback;
constructor hints currently erase reference wrappers and do not prove ownership.

## Constructor-derived receiver evidence

Extraction 0.13.0/rust-calls-v8 preserves optional receiver_type_spelling alongside
the nominal hint and origin span. An explicit annotation takes precedence;
otherwise only reference wrappers around a written struct constructor supply
spelling, retaining the prefix through the nominal name without its field values.
Factories without annotations still provide no receiver type evidence.

The core CallReference field is owned, language-neutral text, not Rust receiver
policy or a parser node. Existing struct-literal producers must supply None when
they have no evidence; Python/C++ do so. Both syntax JSON 0.9.0 and call JSON 0.3.0
expose the optional field. The nominal span remains its original source span;
constructor-derived spelling can additionally contain preceding reference tokens.

Resolution v60 uses the preserved spelling for local binding receiver steps and
uses implementation argument relationships for constructed Self. Seven labeled
compiler/runtime cases cover ownership, borrowed/mutable wrappers, annotations,
an annotated factory, generic Self and earlier trait precedence. A nested
reference control executes successfully but remains unresolved by this fallback;
missing spelling/origin or mismatched type spelling also abstains. Mutable
borrowing from an owned binding still requires explicit binding mutability
evidence; nested dereference and trait-default applicability remain open.


### Implementation parent evidence (rust-call-resolution-v64)

Inherited-default applicability requires one complete enclosing-module chain.
Enclosing symbols must be modules without attributes, have consistent parent IDs
and strictly nested spans, and each must have exactly one complete declaration
record. Every enclosing declaration record must have its module symbol. Removing
a module symbol cannot erase its recorded macro uncertainty and promote a nested
implementation to file scope. This cross-check uses normalized facts; no parser
types enter project resolution or the core report model.

A compiler-backed procedural attribute redirects an implementation to another
type. Removing its module symbol previously selected a default returning 9 while
the executable selected an inherent method returning 1. The resolver now abstains.
Controls cover missing/duplicate/incomplete declaration records and orphan or
duplicate module symbols. Complete nested implementations retain their targets.
Simultaneously missing all parent symbols and declaration records still cannot be
distinguished from file scope by this model; explicit implementation context
provenance remains an open requirement.


### Owned receiver lookup order (rust-call-resolution-v65)

Ordinary same-module name matches no longer bypass receiver ordering for owned
receivers. A by-value trait default can precede the shared-borrow step required
by an inherent method, even when that inherent method is declared beside its
type. Explicit qualified calls retain ordinary lookup, and established borrowed
and alias applicability paths remain separate. Receiver-step extraction is
shared between the decision to check ordering and candidate selection. Empty
checked receiver results cannot fall back to an unvalidated ordinary target.

The compiler-backed same_module_defaults fixture asserts an owned receiver calls
the trait default returning 9, while a borrowed receiver and an explicit qualified
call select the inherent body returning 1. All three enter the accuracy corpus.
The initial broader reorder lost existing borrowed/alias coverage and was
replaced; all prior fixture records remain unchanged in the final implementation.


### Lifetime-only implementation applicability (rust-call-resolution-v66)

Owned receiver candidate selection recognizes complete implementations covering
every lifetime of a lifetime-only nominal declaration. Each target position must
be an independent anonymous lifetime or a distinct declared, unbounded lifetime
parameter. Declaration and implementation constraints, fixed static lifetimes,
repeated regions, type/const parameters, unused parameters and missing/incomplete
declarations are not treated as universal. No caller lifetime is guessed or
erased to justify a restriction. Nominal identity and receiver ordering remain
separate checks. The change uses normalized generic evidence without new shared
model fields or parser dependencies. Three compiler-backed corpus cases exercise
anonymous, named and independently quantified lifetimes; eight damaged-evidence
controls verify conservative handling of restrictions and missing declarations.


### Written binding mutability (extraction 0.16.0, rust-calls-v9, resolver v67)

Call evidence now carries receiver_binding_mutable: true/false when Rust sees a
complete simple let or parameter binding, null when unavailable. Shadowing uses
the same lexical binding as receiver type extraction. Attributed bindings remain
unavailable, including attributes separated from the binding by comments. Other
language producers currently emit null. Mutability is written evidence, not a
borrow-checker guarantee or proof of capture legality.

Owned receiver steps are value, shared borrow, then mutable borrow only with
positive binding evidence. Earlier trait methods still precede that last step.
Reference receivers retain their existing behavior. Machine contracts advance
to syntax schema 0.11.0 / syntax-analysis-v7 and call schema 0.4.0. Both reports
preserve true, false and explicit null, including source type provenance.
Compiler/runtime fixtures cover mutable locals, mutable parameters and trait
precedence; evidence controls cover missing/immutable flags and shadowing.


### Local trait competition at external boundaries (rust-call-resolution-v68)

A member call cannot be reported as external merely because its written type
expands into a standard namespace. At the original call site, a visible local
trait declaring the method now requires unresolved applicability/precedence
evidence before accepting that boundary. This is a positive-competitor guard,
not proof that the trait applies or that no unindexed competitor exists. Explicit
qualified calls keep their behavior; no fake local symbols represent external
types. The rule and visibility query remain Rust-owned.

Compiler evidence: a local Trim implementation for String overrides str::trim
through receiver lookup even for a borrowed String. The former external claim
was wrong. Direct, renamed and anonymous trait imports now abstain; a sibling
function without the trait import retains its plain external boundary. The
accuracy corpus keeps the known local target label so this case counts as an
abstention, not a recovered target. Recovering local dispatch on standard types
and the three ordinary owned String boundaries remains open.

Rust's method-name index now normalizes raw-identifier prefixes on both indexed
methods and queries. The external-competition controls cover plain/raw declaration
and invocation spellings across direct, renamed and anonymous trait imports.
Written display identities remain intact.

Checked initial &mut String receivers retain the known inherent push/push_str
boundary, which precedes same-step trait methods. The canonical path must match
the standard boundary selected by lookup; unused later fallback paths do not
undermine it. A compiler control implements a conflicting local Push for String
and confirms the inherent method wins. Other external signatures and receiver
steps remain unmodeled. Raw method-name normalization also applies to inherited
default override inventories; same-module default tests include raw calls.


### Standard member identity boundary

The initial String mutator rule now consumes StandardMember identity and optional
inherent receiver evidence from a separate standard_members catalog. Only the
first standard boundary selected by ordinary lookup can establish identity;
incomplete, unchecked and competing paths remain unavailable. Supported std/alloc
String paths share one StandardType, while unknown method signatures remain
explicitly absent. Raw identifier prefixes are normalized per path component.
ReceiverSteps, rather than the prelude module, interprets initial-step precedence.
This refactor preserves resolver and report versions and existing supported call
outcomes; external trait target selection and owned String recovery remain open.

### External nominal implementation matching (rust-call-resolution-v69)

Method search accepts a nominal identity independently of a local declaration.
`Nominal::Local` borrows an indexed symbol; `Nominal::Standard` carries catalog
identity without constructing a symbol, location or source span. Local matching
retains its declaration checks. Standard matching resolves the written impl type
in its declaration context and requires a unique complete implementation site,
known method inventory, applicability and caller-visible trait identity.

For the checked String `trim` boundary, explicit local trait methods at supported
receiver steps precede the standard `str` method reached through dereference.
`external_candidates` owns this selection; the standard catalog supplies identity
and the dereference boundary, and `method_candidates` supplies implementation
matches. Unknown signatures, method constraints, attributed or incomplete trait
and implementation context, and unvalidated competing inherited defaults cause
abstention. The initial mutable-reference String push/push_str rule remains.

Compiler-backed controls cover owned/shared receivers, direct/renamed/anonymous
trait imports and raw declarations/invocations. Damaged-evidence controls require
abstention. This is bounded standard-type support, not general external type
inference, dereference analysis or compiler-equivalent method resolution.

The nominal foundation now owns `StandardType` and its canonical paths independently
of the standard-method catalog. Method matching consumes that identity directly;
`standard_members` adds supported signatures and dereference boundaries. No
resolution behavior, report schema or definition version changes in this move.

### Preserve selected owned standard boundaries (rust-call-resolution-v70)

A selected checked String trim/clone/push/push_str boundary now stays in external
lookup after the local trait competition check. Local nominal search no longer
reinterprets an unused unchecked fallback as failure for these catalogued members.
Unknown catalog members retain conservative behavior. This reports an external
boundary, not a fabricated local declaration or a compiler-resolved standard body.

Compiler/runtime fixtures cover the four owned members and a consuming local trait
method that wins before the inherent borrow: that competitor still requires
abstention. Existing local Trim selection, initial mutable-reference mutator,
shadowing and raw-identifier controls remain. The three repository sites previously
lost to unchecked fallback scanning are recovered. External/unindexed trait
availability and broader method applicability remain incomplete; the catalog does
not prove the absence of every possible trait competitor.

### Unindexed imported competitors (rust-call-resolution-v71)

A checked String member boundary now abstains when a visible imported item lacks
complete indexed, unattributed declaration evidence. Such an item might be a trait
with a method that precedes the standard receiver adjustment. Module wildcards
also retain uncertainty. Name lookup uses the caller's module and lexical import
scope, including renamed and anonymous imports. This check does not assert that
an unknown imported item is a trait; even an external struct import can therefore
reduce coverage until its declaration kind is established.

The initial mutable-reference String push/push_str inherent rule remains exempt:
it wins at that receiver step. Explicit associated calls and other nominal types
retain their existing behavior. Compiler/runtime controls use a real dependency
outside the analyzed root; borrowed and owned trim execute that trait method.
The analyzer previously reported String::trim and now abstains. Eight combinations
cover direct/renamed/anonymous/wildcard imports at module/block scope, with a nested
module that cannot inherit those imports as the standard-boundary control.

This is a bounded correction, not a general proof of absent trait competitors.
External trait target selection, macro-generated imports and other standard types
still require more evidence. False claims take priority over preserving coverage.

### Explicit trait member inventory (rust-call-resolution-v72)

Indexed trait identity no longer implies known member enumeration. Rust records
exact-span callable member inventories for traits using the same bounded written
member scanner as implementations. Required signatures and default function
bodies are enumerated; macros, attributes, recovery and supertrait bounds retain
unknown enumeration. The record does not claim macro expansion or inherited
method closure. Missing records, conflicting duplicates and mismatched spans also
remain unknown. Known names must have matching indexed trait methods before the
inventory can establish absence of a competitor.

This closes a compiler-confirmed String trim false claim when a macro generates
the trait's method. Both an imported trait and a same-module trait now abstain.
The uncertainty reason covers declaration and member evidence rather than only
unindexed imports. Schema/extraction migration is documented in
LIBRARY_ARCHITECTURE.md. Generic inherited member closure and externally supplied
item-kind evidence remain open.

### Trait and callable namespaces (rust-call-resolution-v73)

Written callable values no longer compete with traits during trait identity
selection. A trait and function can share one name in Rust; retaining both as
ambiguous type candidates previously hid the trait and allowed a false standard
String boundary. The same exclusion is applied when recognizing a trait method
requirement as a declaration rather than a missing implementation.

The pure namespaces module excludes known callable kinds from type candidates;
it retains all other kinds and does not infer that a remaining declaration is a
trait. Requirement recognition also requires a nonempty type candidate group,
avoiding a vacuous match after filtering. Compiler/runtime fixtures verify trait
method and same-named free-function targets independently, including renamed and
raw aliases. This is not complete namespace-aware lexical lookup: earlier path
construction and external declaration-kind evidence remain separate concerns.
