# Rust Cargo and module resolution

This is the current reference for Rust target selection and written module layout.
The analyzer reads manifests and parsed source facts as data. Production analysis
never executes Cargo, rustc, build scripts or procedural macros. Tests use offline
Cargo commands as independent controls.

Current provenance is `rust-tree-sitter` 0.23.0, `rust-module-resolver` 0.23.0 and
`rust-module-resolution-v23`. Written calls use `rust-calls-v10` and
`rust-call-resolution-v93`.
These versions describe separate contracts; compare report provenance before
interpreting changes between reports. Broader calls, metrics and documentation
rules are in [Rust analysis](RUST_ANALYZER.md).

## Cargo target selection

Discovery considers inventoried source paths and manifests above selected files.
A selected target supplies a module context; one file can have several contexts.

- `autolib`, `autobins`, `autotests`, `autobenches` and `autoexamples` explicitly
  override automatic discovery for their category. Explicit declarations remain
  eligible when automatic discovery is disabled.
- In edition 2015, including an omitted edition, a nonempty explicit target list
  disables automatic discovery of that category by default. Edition 2018 and later
  enable it by default. Workspace-inherited edition handling is shared with
  dependency namespace availability.
- Explicit binary, test, bench and example declarations require a nonempty string
  name. Missing, empty, whitespace-only and non-string names receive a diagnostic
  and no invented target identity. This is not complete Cargo name validation.
- Explicit paths take precedence. Omitted paths for named binary/test/bench/example
  targets are inferred only from a unique conventional flat file or `name/main.rs`.
  The package-named binary also considers `src/main.rs`. Competing inferred paths
  are not selected.
- Explicit names and normalized explicit paths suppress automatic duplicates only
  within their own category. Sharing a source across categories preserves both
  contexts. Automatic layouts include `src/bin`, `tests`, `benches` and `examples`,
  with flat files and named directories containing `main.rs`.
- Automatic candidates are grouped by category and Cargo name after explicit
  precedence. Multiple sources reject the group; `src/main.rs` participates in the
  package-named binary group. Explicit declarations are grouped before source
  lookup, so repeated names are rejected even for identical or missing sources.
- Library declarations/default `src/lib.rs` and configured/default build scripts
  are also recognized. `package.build = false` disables the build-script target.
  Library path/name validation is not a complete Cargo implementation.

Rejected target groups produce manifest-qualified diagnostics while unrelated
selected targets remain available as partial context. Missing names, duplicate
explicit names and automatic conflicts have distinct issue types. Automatic
conflicts suggest an explicit path; duplicate declarations require unique names.
This partial result does not imply Cargo accepts the manifest.

Loose `lib.rs`/`main.rs` fallback applies only when no Cargo packages were found.
An empty or conflicting target selection in a known package cannot regain roots
through that fallback. Unlinked files remain visible with diagnostics.

## Dependency contexts

Normal, development and build bindings retain their scope. Build-script contexts
use build dependencies. Development bindings are available for integration tests,
examples and benches; their use in ordinary library/binary contexts remains
conditional because test configuration is unknown. Optional and platform-specific
bindings also remain conditional. Workspace-inherited bindings retain the
consumer's optional flag.

Local path dependencies must match declared package/library evidence. Missing or
unavailable bindings cannot borrow an unrelated repository identity. Qualified
namespace evidence is supplied to call resolution without rereading manifests;
modern-edition extern-prelude availability and lexical shadowing still apply.
The analyzer does not evaluate features, target predicates, registry installation,
arbitrary workspace exclusions or build-script output.

## Source directories

The directory is attached to a module context, not inferred solely from a file's
name. Catalog traversal and dependency lookup use the same directory rules.

| Written context | Child search directory |
| --- | --- |
| Cargo root, including a custom filename | Beside the root source |
| External file loaded with `#[path]` | Beside the loaded source |
| Ordinary external `worker.rs` | `worker/` beside the source |
| Ordinary external `mod.rs` | Beside the source |
| Ordinary nested `lib.rs` or `main.rs` | Its stem directory; the name alone does not make it a root |
| First ordinary inline module | Current source-context directory plus its module name |
| First inline module with a path override | Source parent plus the override, replacing any implicit file-stem directory |
| Later inline module | Established directory plus its override or default module name |
| Inner path attribute in an already-loaded external file | Beside that file; the value does not reload a source or select a new directory |

For an ordinary `mod child;`, lookup considers `child.rs` and `child/mod.rs` and
requires a unique inventoried candidate. An external path declaration uses its
written path relative to the appropriate owner directory. Paths are normalized
lexically; this is not compiler-grade filesystem, symlink or crate validation.

A queue entry owns its module identity, source path and directory together.
Directory ownership is applied before catalog consistency checks. Repeated visits
cannot overwrite pending evidence. Different source files or effective directories
for one identity produce resolver errors; normalized equal inline paths converge.
Distinct identities can use the same physical file with different directories.
Traversal retains cycle and depth guards.

## Attribute evidence and errors

Private checked interpretation uses Syn 2 to decode preserved attribute source.
External include facts contain decoded ordinary-string values, including Unicode
and ASCII escapes; raw strings retain literal backslashes. Raw identifiers such as
`r#path` and `r#cfg_attr` retain their built-in meaning. A qualified attribute such
as `tool::path` is not treated as the built-in `path` attribute.

Invalid, nonliteral or duplicate path attributes are rejected. `cfg_attr` that can
change a path requires feature evaluation and is rejected; conditional inspection
has a nesting limit. Other written `cfg` alternatives remain in the graph rather
than selecting an active configuration.

For unsupported external path evidence, extraction emits
`unsupported-module-path` and retains the written declaration name. Project lookup
checks the attribute before considering any same-named source, so that name is not
a silent fallback. Invalid inline/file path evidence also produces explicit
resolver errors. These checks are not general Rust attribute validity checking;
for example, accepting source facts is not proof that crate-level attributes are
compiler-valid.

## Implementation boundaries

| Private module | Responsibility |
| --- | --- |
| `cargo_targets` | Static target selection and owned target issues from manifest context and inventoried paths |
| `cargo` | Package/dependency interpretation and manifest-qualified target diagnostics |
| `module_attributes` | Checked Rust attribute interpretation into owned strings or errors |
| `modules` | Written source discovery, inline ownership, directory rules and catalog queries |
| `project` | Select roots, resolve imports and assemble project results/diagnostics |

Parser types stay within Rust interpretation. Core consumes owned normalized
facts and graph results without Cargo, Rust attribute or directory-layout rules.
Child discovery borrows facts and returns owned source records; traversal owns the
queue and cycle checks. The [architecture guard](scripts/check_architecture.py)
enforces private dependency direction and checks source-level cycles. It is a
regression guard, not a complete compiler dependency proof.

## Verification and limits

[Cargo target tests](crates/analyzers/rust/tests/cargo_targets.rs) compare static
selection with offline Cargo metadata. [Module layout tests](crates/analyzers/rust/tests/module_layout.rs)
check custom roots, shared files, attributes, directory ownership and conflicting
alternatives against compiler controls. They share
[repository setup](crates/analyzers/rust/tests/support/mod.rs) and an
[offline compiler/runtime helper](crates/analyzers/rust/tests/support/compiler.rs).

The current suite covers 112 target-metadata scenarios and 61 layout compiler
scenarios. Layout assertions compare analyzer targets with the fixture's expected
source. Compilation alone does not automatically certify those static labels or
execute decoy bodies. Four additional executable layout scenarios print the
selected leaf function's `file!()` value and compare that observed source identity
with the analyzer target, while competing files contain the same reporting body.
They cover escaped external paths, inline ownership, inner file attributes and raw
attribute names. The separate labeled accuracy corpus supplies further
compiler/runtime evidence; neither corpus establishes repository-wide accuracy.

Graph edges cover written module declarations/imports. They do not cover every
qualified expression or establish runtime coupling. Unlinked source, unavailable
namespaces, cfg/macro uncertainty and unresolved paths remain material limits.
Target-name/path validation, full edition semantics, feature activation, registry
identity and compiler-grade visibility/type checking are incomplete.

Inherent candidate searches use known Cargo identities for the nominal type and
candidate source. With stable type declaration evidence, an implementation in a
different known crate cannot supply an inherent method. This check uses the
module catalog and verifies each symbol's source path; unlinked or missing
identities remain unknown. The defining crate of an imported type is used, not
the caller's crate. Trait candidate searches are not filtered by this rule.

Applied implementation matching resolves local written declarations before
wildcard imports, then uses type-namespace lookup for imported and crate-qualified
targets. Type aliases require checked expansion; unavailable substitution stays unknown.
Header lookup borrows the implementation's enclosing lexical scope separately
from the method symbol, so method-body paths cannot introduce false uncertainty.
Member macros under a stable implementation header leave the callable inventory
unknown without making module exports uncertain. Other unscoped macro evidence
retains the existing conservative export boundary.
Method search requires a borrowed name-lookup context independently of optional
trait policy. Trait-context `Self::method` uses the same implementation-type
identity helper as ordinary method selection; the duplicate lexical matcher has
been removed. Qualified names and renamed imports preserve inherent precedence
and local type shadows. Generic alias substitution remains unavailable. Bare
`Self` constructors use the same checked nominal lookup. Every `Self` form
requires a stable implementation header before constructor, method, receiver or
variant selection; a transformed header cannot establish the written owner. Closures use their enclosing method's declaration
context; ordinary nested functions do not inherit `Self`. Missing implementation
facts remain unknown rather than inferring identity from formatted owners.

Final local target claims require complete, known-scope declaration identity and
stable implementation headers where recorded. This check is independent of the
lookup route and does not initiate a fallback after failed target evidence.
Preserved-definition evidence is distinct from exclusion evidence: derive can
append items without replacing its input, and prelude controls affect lookup.
Unknown attributes (including unmodeled derive helper attributes) stay uncertain.

Call-source checks begin during extraction, independently of target identity.
Attributes on a call or its enclosing function, closure, implementation,
module or file can require expansion. These set the existing language-neutral
`preprocessing_uncertain` fact before lookup. Known declaration-preserving
attributes remain accepted. Compiler-backed tests cover rewritten caller bodies
and a diagnostic-only control.

Checked literal module-path attributes preserve collected call bodies; their
source ownership remains the responsibility of module resolution. The source
check reuses module attribute decoding, including raw identifiers and inner
attributes, instead of guessing literal syntax or module directories.

### Calls in Rust tests

A bare `#[test]` on a module-level function can preserve its written calls,
including calls in closures. An enclosing `#[cfg(test)]` selects the test body
without rewriting it. The graph describes that body when selected. It does
not predict which tests Cargo will run.

The syntax report checks named imports across the whole module, including
aliases written after the test. The call graph additionally checks each Cargo
root, the implicit prelude, possible macro imports and wildcard exports.
A `use super::*` in a test module requires evidence from the parent module.
An expression macro in a constant initializer cannot import names into the
surrounding module. An item macro can.

If a procedural attribute could take the name `test`, the graph retains
`preprocessing_uncertain` and reports the call as unavailable. This also
applies to qualified test attributes, unlinked files, disabled preludes and
other possible body rewrites. The analyzer conservatively treats root
`extern crate` declarations as potential macro imports. Ordinary call lookup
still requires independent evidence for the target, so a conditional import
can leave a call unresolved.
