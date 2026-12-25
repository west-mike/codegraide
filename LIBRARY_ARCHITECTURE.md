# Library boundaries

Core consumes owned, normalized evidence. Language analyzers own grammar nodes,
extraction, project resolution, documentation intent and versioned provenance.
The CLI composes shipped analyzers/resolvers and owns arguments, output selection,
terminal text and exit codes. No new workspace crate or plugin protocol is needed.

## Core dependency direction

| Layer | Responsibility | Depends on |
|---|---|---|
| `source_model`, `paths` | File/language IDs, categories, source coordinates, lossless path encoding | Standard library |
| `inventory_model` | Inventory and physical-line count values | Source model |
| `classification` | Default recognition, independent of installed analyzers | Source model |
| `analyzer`, `call_flow` | Normalized facts, traits, spans and structural flow | Source model |
| `analyzer_registry` | Analyzer composition and explicit extension dispatch | Analyzer contract, classification |
| `analysis_model` | Completed analyzer runs | Analyzer contract |
| `repository_model` | Selection and completed repository aggregate | Analyzer results, documentation/review results, source IDs |
| `documentation_model` | Coverage data, counts and threshold helpers | Analyzer contract, source model |
| `review_model` | Policy configuration, review results and pure value helpers | Analyzer contract, source model |
| `documentation`, `review` | Aggregation and policy evaluation | Completed facts and definitions |
| `analysis`, `inventory` | Discovery, I/O and orchestration | Domain data and evaluators |
| `dependencies`, `calls`, `graph` | Resolution evidence and graph algorithms | Domain facts |
| `dependency_resolver` | Project resolver composition and execution | Resolution contract, repository result |
| `dependency_view`, `dependency_query` | Graph selection and traversal | Graph data; never renderers |
| `source_json` | Shared JSON source coordinates | Source model; never report assembly |
| Report/render modules | JSON, static and interactive output | Domain results and views |

`scripts/check_architecture.py` resolves explicit crate/facade references to
source owners, rejects source-level core cycles and guards foundational imports.
It also guards Rust analyzer module direction: `cargo` depends only on private
name/path operations, while `bindings` and `flow` use low-level borrowed `nodes`
helpers. Neither imports the extraction module. Manifest and module resolution
consume owned data; parser lifetimes stay inside extraction. The guard rejects
cycles in both core and Rust and recognizes grouped module imports.
It is a regression guard, not a complete Rust parser or compiler dependency proof.

## Extending analysis

Implement `LanguageAnalyzer` and register it in `AnalyzerRegistry`. `analyze`
borrows input bytes only for the call; the returned facts own their strings and
collections. `&mut self` permits parser reuse without leaking parser lifetimes.
Use `register_extension("ext", language)` after registration for a language or
extension outside built-in recognition. Associations are explicit, case-sensitive
and reject invalid or duplicate extensions and absent analyzers.

Shared review coverage uses actual analyzed paths plus recognized unsupported
source. A parse-only analyzer does not establish metric completeness. Languages
without analyzers remain unsupported, including JavaScript, TypeScript, markup,
stylesheets and common scripting languages. Unknown extensions cannot reliably
be identified as source: register an association or use an explicit scope. No
claim of universal source recognition is made.

`repository_diagnostics` lets an analyzer explain population-specific limitations
without adding language branches to core orchestration. Call report definitions
are supplied by analyzer-owned `CALL_DEFINITIONS`; constructing a graph with an
arbitrary language label does not invent resolver provenance.

`DependencyResolver` remains independent of call resolution. Graph construction,
selection, reachability, policy and rendering can be called independently.
`ProjectNamespaceBinding` carries resolver-provided name availability and certainty
without inventing written references. Consumers choose their language's lookup
rules; dependency graphs still consume actual reference resolutions. This allows
call resolution to reuse project evidence without reading manifests itself.

## Identity and certainty

- Syntax `SymbolId` is local to a file. It is never an exception key.
- `policy-v1` identities encode language, normalized repository-relative path,
  symbol kind, qualified name and duplicate occurrence with length-prefixed
  components. Preceding edits preserve named identities. Renames, owner changes and duplicate
  reordering can change identity. Signature/body edits alone do not revoke an
  exception; this is not a semantic fingerprint of unchanged behavior. Exceptions deliberately approve
  future measurements of that named callable within their stated bound.
- Legacy/unmatched exception IDs suppress nothing and require human review.
- Spans use half-open byte bounds and one-based display coordinates. Source
  consumers validate bounds and UTF-8 boundaries before slicing.
- Exact graph relations mean the resolver established the written target under
  its documented rules. They are not runtime dispatch or compiler-parity claims.
- Snapshot v2 distinguishes labels from identity: local paths and contextual
  boundary ownership participate in keys. It retains available graph/filter/
  resolver provenance, tracks isolated node changes, and warns when provenance
  differs or commit identity is unverified. A free-text label is never a commit.

## Documentation and review budgets

Analyzers supply documentation eligibility and audience. Core reports written
public, internal, test and unclassified populations without guessing language
visibility. Audience counts include test evidence while the default coverage
denominator excludes tests. Python public intent follows naming/nesting
conventions; Rust follows bare `pub` plus explicit/conventional test scopes.
These are distinct versioned definitions, not interchangeable quality scores.

Review context keeps a complete cheap change-reference index. It budgets named
changes across files before closures, then expands graph neighbors and signature
type candidates separately. Expanded bodies, relations and source bytes remain
bounded. Omitted references support `--symbol`/`--body` continuation.

## Compatibility and retained boundaries

Public root Rust exports remain available. Some Rust field names intentionally
become language-neutral (`modules`, `runtime_version`); existing JSON keys
`cpp_modules` and `python_version` remain as compatibility wire names. New
provenance/population fields are additive. Review identity/analysis and Rust
resolution/documentation definition versions identify changed semantics.

Standalone physical-line counters live in their language packs. Core `lines`
aggregates only explicitly registered counters; `line_counter` owns physical-line
partitioning, normalized line kinds and extension dispatch. Library inventory
defaults perform discovery with no syntax counters. The CLI composes Python, Rust,
C and C++ counters without initializing parsers. Unknown languages receive no
invented comment counts; totals and by-language entries cover counted files only.
Presentation adapters may use language-specific highlighting and labels.
Core selector separators and path grouping are display/configuration conventions,
not an inferred universal AST. Call/dependency architecture group configuration
formats remain distinct compatibility surfaces.

Large parser/index builders retain cohesive language-specific rules. Their
orchestration now separates item registration, control-flow families, module
cataloging, call indexing, resolver composition and context expansion. There is
no target maximum function length or aggregate quality score.

Rust dependencies intentionally cover declarations/imports. Qualified expression
references, compiler-grade reexports, cfg/macro evaluation, dynamic calls, churn
and ERDs require separate capabilities. Conservative uncertainty is preferable
to a fabricated exact edge. The maintenance preset reports these limits rather
than implementing speculative semantic or runtime systems.

The CLI call command uses `call_command` for request validation, language
selection and graph preparation. Its handler owns terminal messages, report
serialization and publication. Preparation returns owned results through Result;
errors retain command context without printing from the preparation layer.

Dependency command preparation likewise owns validation, resolver selection and
graph/query assembly in `dependency_command`; main owns presentation and
publication. Resolver environment metadata is validated with actionable errors
instead of unchecked map indexing or numeric conversion panics. Rust and C++
share owned named-alias evidence while keeping their resolution rules private.


Lexical visibility regions are normalized source spans in `AnalysisFacts`, not
shared parser scopes or a universal AST. Rust indexes them privately against
symbols and borrows the stable symbol table during lookup. Scope interpretation
and shadowing rules remain analyzer-owned; other languages can supply their own
regions without adopting Rust semantics.

SourcePosition and SourceSpan belong to source_model and retain their existing
public exports through the analyzer facade. Shared JSON spans/positions and their
conversion belong to source_json. Analysis reports and call reports consume this
small serializer independently; the architecture guard restricts source_json to
source_model and rejects call_output reaching full analysis-report assembly.
JSON field names and schema versions are unchanged by this ownership refactor.

Rust's inherent-method candidate lookup consumes owned implementation facts,
import expansion and symbol visibility independently of call-form handling.
Its direct module dependencies are guarded to imports/paths/scopes/implementation_patterns. Namespace
path expansion now resides in the pure paths helper rather than project I/O.

Rust member receiver selection is isolated in private `receivers`, which depends
only on shared owned signatures/symbols. It returns a borrowed candidate, leaving
candidate discovery to `inherent` and routing/outcome construction to `calls`.
The architecture guard prohibits dependencies from `receivers` into other Rust
modules. Receiver syntax rules remain language-specific rather than entering core.

Rust implementation argument relationships are compared in private
`implementation_patterns`, which depends only on `paths` and shared written
TypeImplementation facts. It returns applicability, exclusion or uncertainty;
it cannot read parser nodes, imports, scopes or project files. Nominal identity
and visibility remain candidate-discovery responsibilities. The architecture
guard enforces that separation.

Rust alias applications have a separate typed, validated reference-argument
record in private `type_applications`, with only lexical path helpers as a
dependency. Imports retain this record; callers supply its applicability context
to inherent discovery. Discovery no longer reads a source implementation to
invent alias type arguments. All interpretation stays inside the Rust analyzer,
and original shared alias/call evidence is preserved.

Private Rust `modules` owns written module discovery, source-directory rules,
inline ownership and catalog queries. It accepts parsed source facts and selected
root paths; it cannot access Cargo packages, manifest parsing, import binding or
call resolution. `project` selects Cargo/loose roots and combines package and
module diagnostics with resolved imports. Child discovery returns owned identity,
path and directory values; traversal owns queue and cycle/depth checks. Shared
call/import consumers read module helpers directly instead of passing through
project orchestration. The architecture guard allows `modules` to depend only on
private path and module-attribute helpers. `module_attributes` interprets preserved
Rust attribute source with Syn 2 and returns owned strings or errors; it has no
private project, catalog, import or call dependencies. These remain Rust semantics over normalized core evidence,
not a universal module-layout convention imposed on other analyzers.

Current Cargo and module semantics, diagnostic boundaries and compiler controls
are summarized in [Rust Cargo and module resolution](RUST_MODULES.md).

RepositoryAnalysis, AnalysisSelection and AnalysisTargetKind are defined in private
repository_model and retain existing public exports. Dependency resolver contracts
and report adapters import that model directly. The architecture guard rejects
paths from repository_model or dependency_resolver back to analysis orchestration,
inventory execution, report assembly or documentation/review evaluation.
RepositoryAnalysis aggregates DocumentationCoverage and ReviewEvaluation through
their data modules.

Documentation result types and pure count/threshold helpers live in private
documentation_model. Coverage evaluation, review policy and report adapters use
that data boundary; existing public exports remain available. Counter mutation
helpers are crate-visible so evaluation can build counts without exposing new
public methods. The guard excludes documentation evaluation from the repository
result and dependency-resolver dependency trees.

Review policy configuration, result types and pure value helpers live in private
review_model. Loading, validation and evaluation stay in review. Rust permits an
inherent implementation in another module of the same crate, so the existing
public ReviewPolicy::resolve convenience method remains available without moving
filesystem or parsing imports into the model. The model is not independently
packaged: this guard checks source dependency direction, not removal of the public
loading method. Pure risk/exception helpers are crate-visible for the evaluator.

CallReference retains optional receiver_type_spelling as owned language-neutral
text alongside the nominal hint and source span. Analyzer packs decide which
spelling they can substantiate; Rust interprets its reference layers in its own
receiver module. Python and C++ leave it absent. Report adapters only serialize
the evidence (syntax JSON 0.9.0, call JSON 0.3.0); no Rust borrowing rule enters core.

Dependency module hierarchy is supplied by analyzer packs through optional
LocalModule.parent_hierarchy segments. Some(empty) means the display root; None
uses repository directories. Rust module catalogs own crate/target grouping, and
Python catalogs own package-initializer grouping. The shared HTML hierarchy builder
does not inspect language IDs or parse their module-name conventions.

Display hierarchy is excluded from LocalModule equality/order, preserving graph
identity and edge matching. The catalog deterministically combines absent and
known hierarchy metadata; competing known hierarchies produce an actionable
ConflictingModuleHierarchy error. Existing LocalModule::new callers need no new
argument; direct struct-literal producers must supply the optional field. Built-in
rendered grouping and wire schemas are preserved. Other language-specific
renderer labels and line-scanner dispatch remain separate audit targets.

Local dependency node/candidate kinds come from resolver unit semantics, not
language names. CLI retains the typed DependencyUnitKind and applies it through
DependencyJsonReport::with_local_unit_kind; context-free JSON constructors default
to modules. HTML uses its existing explicit presentation for both nodes and
candidates before calculating visual labels. Thus an arbitrary language can use
file units, and even a C++-named input can explicitly request module presentation.
C++ JSON context-dependent candidates now consistently say local-file, matching
their nodes and HTML candidates (previously JSON candidates said local-module).
This corrects a label value within the existing schema; graph identities and
resolution outcomes are unchanged. Short-name parsing and the standard-library
detail label remain separate presentation audit targets.

Applying HTML file-unit presentation before label construction also fixes
extension-only visual labels: main.cpp and item.h retain their filenames instead
of cpp and h. The fixed C++ two-context fixture verifies that only those filename
labels and the inconsistent JSON candidate-kind labels change.

Dependency short labels are supplied by DependencyResolver::display_label, whose
default preserves the full name. Rust owns Cargo target/module shortening and
Python owns dotted-module shortening. CLI materializes per-view node labels and
passes them through DependencyExplorerPresentation.node_labels; these render-only
inputs are not duplicated in the serialized payload. File units retain the
existing filename fallback. Shared rendering never interprets Rust target IDs or
Python module separators, and unknown module names remain intact without supplied
labels. Standard-library candidate details use the neutral Standard library label.
The resolver formatter takes only text and returns owned text; it has no renderer
or graph type dependency. Graph identity and hierarchy metadata are unchanged.

Physical-line definition `physical-lines-v2` corrects Rust lifetime/label handling
and limits nested block comments to Rust. C and C++ close at the first terminator.
Raw-string opening conventions are selected per dialect. These remain lexical
counts of written source, not preprocessing or compiler validation. Compiler-accepted
fixtures expose the former lifetime and C++ nesting miscounts; character escape
and nested Rust comment controls protect the corrected distinctions. These corrected scanners are now owned by language packs, with explicit standalone
registration in inventory options.

`InventoryOptions::line_counters` and the third argument to
`RepositoryLineCounts::analyze` explicitly select line-count support. This changes
library default composition: callers who previously received built-in counts must
register their counters. `LineCounterRegistry::set_counter` installs/replaces a pure
function; `set_extension` supports custom, case-sensitive recognition without a
core language allowlist. Core validates one-file totals and the source/comment/blank
partition before aggregation. The generic line iterator gives an `FnMut` closure
borrowed line slices, allowing private lexical state to persist across lines.
C/C++ and Rust own separate scanners because comment nesting, apostrophes and raw
strings differ. No Rust pack dependency on the C++ pack is introduced.

Repository syntax analysis never returned inventory line counts; it previously
computed and discarded them. Its discovery now uses the empty default counter
registry, avoiding that unused pass. Analyzer registration remains independent
of standalone line counting. CLI inventory output and physical-lines-v2 semantics
are preserved; source discovery totals remain distinct from counted-file totals.

Rust and C/C++ line scanners advance active strings through a private state method.
It borrows raw terminators in place and clears closed state after the borrow ends;
StringState is no longer Clone. This removes per-byte terminator allocations and
separates string consumption from comment/quote opening policy. No line definition
or public contract changes.

Rust call-resolution-v61 checks applicable explicit trait overrides before allowing
a visible default body to block receiver selection. Only complete, visible methods
with checked trait identity and supported receiver rank suppress that same trait's
default. Missing implementation/declaration/signature evidence still abstains.
Empty implementation applicability remains unresolved; a new compiler/runtime
fixture labels inherited, overridden, unrelated and hidden trait cases, making
remaining positive abstentions visible in the accuracy corpus. The strict labeled
Rust helper now also rejects inferred outcomes when exact certainty is required.

TypeImplementation now records optional declared_methods: None means unavailable
method enumeration; Some(empty) records a written implementation with no methods.
This is separate from generic/header applicability. Rust extraction 0.14.0 and
implementations query v2 retain explicit method names, but macros, attributes,
conditional or malformed implementations leave enumeration unavailable. Compiler
fixtures distinguish inherited defaults, explicit overrides and macro-generated
overrides. Syntax JSON 0.10.0 serializes the distinction as null versus arrays.
Resolution v61 is unchanged; contextual implementation indexing and default-method
applicability remain outstanding. No parser types enter core facts.

Rust call-resolution-v62 indexes all implementation blocks independently of method
symbols. `implementation_index` owns borrowed per-file facts plus crate/module
context; `trait_defaults` resolves names and checks inherited-default evidence.
The index does not depend on import resolution or call lookup. Empty blocks retain
positive implementation evidence; absence never proves a visible trait inapplicable.
New claims require unique checked nominal/trait names, complete non-lexical context,
complete declared_methods with no override, supported generic applicability,
complete visible declarations and a supported receiver rank. Macros, missing or
conflicting records, attributed contexts and unknown bounds remain unresolved.
Rust extraction0.15.0/generic-declarations-v2 preserves where-only declarations;
only a checked standard Self: Sized constraint is currently accepted for inherited
bodies. Schema and core contracts are unchanged. Tests cover nested aliases, shared
Cargo source targets, missing evidence, macro overrides, local impls and Sized shadowing.

Contextual implementation evidence additionally requires a successfully parsed file;
partial or failed file populations cannot establish inherited-default applicability.

Rust resolution v63 requires attribute-free normalized definition evidence for an
inherited default and its trait, including enclosing declarations and file scope.
Scope merges preserve any observed attribute uncertainty. Unknown definition
evidence cannot establish absence of attributes. Compiler/runtime procedural-macro
fixtures demonstrate method, trait and module attributes renaming the written
method: the prior default target was incorrect, so the resolver now abstains.
No macro executes in production analysis; only isolated test fixtures invoke Cargo.

The labeled Rust audit accepts explicit multi-file fixture projects in addition to
legacy single-source fixtures. A fixture.json roster lists copied inputs and label
counts per file; project source hashes include local dependency manifests and
sources. Projects compile and execute offline through Cargo; this remains test-only.
Call evidence is matched by source path, line and callee, so identical coordinates
in different files do not collide. Project inputs and command working directories
are retained in audit artifacts. The default_attributes_project now puts method,
trait and module procedural-attribute abstention controls into accuracy reporting.
Existing single-source records and scoring definition remain unchanged; labels for
required macro expansion explicitly demand conservative abstention.

Inherited default candidate discovery and validation now belong to trait_defaults.
Private borrowed DefaultBody values keep indexed method and trait identity together;
RankedDefault carries only the validated symbol index and receiver rank back to
associated-call ordering. Discovery, caller availability and declaration/applicability
checks are separate operations. Check order and uncertainty reasons are preserved;
resolver versions and public models do not change for this refactor.


Explorer presentation now follows explicit composition: core ships a neutral
registry/highlighter and shared controls; CLI supplies bundled language rules
through render_call_html_with_adapters. Existing library render functions keep
their signatures but default to plain text and unspecified language ownership.
No analyzer, graph, JSON schema, or resolver definition changes. Language display
callbacks are independent capabilities and trusted application code. CLI owns
the static bundle; moving adapters into language-specific distribution packages
is still a possible future boundary, not a parser dependency in core.


CallReference.receiver_binding_mutable is optional written binding evidence,
independent of receiver type spelling and language-specific borrowing rules.
Rust extracts it for complete simple bindings; other producers supply None.
Core JSON adapters copy the fact without interpreting it. Rust receiver selection
uses positive evidence to add a mutable borrowing step. None is unavailable,
not false; neither value certifies that borrow checking succeeds.


Rust standard-member identity is now represented separately from local symbol
ownership. standard_members::StandardMember carries a checked StandardType and
a borrowed method name; knowing the type does not imply a known signature.
The catalog returns optional receiver evidence, and ReceiverSteps compares that
evidence with its initial step. Prelude namespace expansion owns no method
receiver policy. No local ProjectSymbol, source span or declaration is invented
for standard types. The module depends only on expanded paths and receiver types.

Rust method search now accepts local or catalog nominal identity independently of
local declaration ownership. The borrowed `Nominal` enum keeps existing local
symbols in the index and represents a standard type without fabricated source
facts. Implementation identity, applicability, caller visibility and receiver
ordering remain separate checks. `external_candidates` composes those checks for
local trait methods before a known standard dereference boundary; language-specific
standard signatures and ordering stay entirely within the Rust analyzer. Shared
report models and schemas are unchanged by this refinement.

Pure Rust nominal identity lives in `nominal`, which has no dependencies on other
Rust analyzer modules. Both method implementation matching and the standard-method
catalog depend on that identity layer. Identity therefore does not import receiver
ordering, signature rules, name expansion or candidate selection. The source-level
architecture guard enforces this dependency direction. Standard type identities
remain Rust-owned; they do not become shared core language policy.

Inventory line-count coverage is explicit. `RepositoryLineCounts.evaluated` is
false for a default, unexecuted value and true after every inventoried file has
been checked against the registry. `uncounted_files` contains sorted relative
paths for files without a registered counter. Such files contribute no measured
lines. Successful inventory always evaluates the registry, including when empty;
there is no separate disabled-counting option. Counted files plus uncounted files
must equal the inventoried population. Read failures and invalid counter output
still fail the operation, rather than becoming uncounted files.

Inventory JSON schema 0.3.0 adds `line_counts.evaluated` and
`line_counts.uncounted_files`, using the existing path encoding. CLI text shows
the uncounted file count. Existing measured totals and physical-lines-v2 semantics
are unchanged. Library struct literals must supply the new fields or use Default.
Per-counter definition provenance remains a separate unresolved requirement.

Line-counter provenance is registered with the implementation. Applications may
use `set_defined_counter` with a `LineCounterDefinition { id, version }`, or retain
`set_counter` for explicit unknown provenance. Replacement updates the function
and definition together; it never retains metadata from a replaced function.
Metadata is supplied by the application and is not certified by core. Language
identity and counter identity are separate, so custom extension mappings retain
the actual registered definition.

`RepositoryLineCounts.counter_definitions` records one optional definition for
each measured language. It excludes unused registrations. Inventory JSON schema
0.4.0 replaces `line_counts.definition_version` with
`aggregation_definition_version: physical-line-aggregation-v1`, and adds nullable
`counter_definitions` keyed by measured language. Null means unknown provenance;
a missing key means that language was not measured. The aggregation contract
counts newline-delimited physical lines (including an unterminated final line),
requires one-file results and source+comment+blank=total, and sums measured files.
It does not define language-specific lexical classification.

Bundled analyzer packs publish separate `python-lexical-lines`,
`rust-lexical-lines`, `cpp-lexical-lines` and `c-lexical-lines` definitions, currently
version1. These identify the existing language-owned algorithms previously
reported together as physical-lines-v2; no counting algorithm changes here.
Their source modules and existing fixtures document and test lexical limitations.
CLI composition installs their identities explicitly. Custom metadata can remain
unknown without borrowing the bundled definitions.

`CallableMemberInventory` is owned, language-neutral evidence for an exact
source declaration span. `names: Some(names)` records complete enumeration;
`Some(empty)` differs from `None` (unavailable enumeration). Rust emits these
records for trait declarations, without leaking parser nodes into core. Other
analyzers currently emit no records. Implementations retain their existing method
inventory field; no equivalence with inherited or generated members is implied.

Syntax JSON0.13.0 / syntax-analysis-v9 serializes callable_member_inventories with
nullable names. Rust extraction0.17.0 supplies the new evidence; resolverv72 uses
it. Library AnalysisFacts literals must supply the new vector or Default. No call
reference or call JSON shape changes. Missing/conflicting/incomplete inventory
records do not prove a trait empty.

Rust imported-item lookup is separate from trait policy. `imported_items` resolves
the selected declaration group and checks scope, completeness and attribute
uncertainty. It returns borrowed indexed declarations or unknown evidence; it
never infers declaration kind from a name or treats unknown evidence as an empty
candidate set. Trait visibility consumes those declarations and applies its own
member-inventory requirements. The architecture guard permits imported_items to
depend only on name lookup, excluding trait and method selection policy.

Rust owns a pure namespace-exclusion policy over shared SymbolKind values.
Trait identity lookup and implementation requirement recognition use the same
policy; core does not assign Rust namespace semantics to symbol kinds. The policy
excludes written callable values while retaining uncertain non-callable kinds.
It neither performs lookup nor selects a method, and the architecture guard
permits it no Rust module dependencies.

Implementation header stability is independent of presence and member inventory.
`TypeImplementation::header_stable: Option<bool>` records analyzer evidence that
written target, interface and generic header remain unchanged whenever the
implementation exists. `None` means missing evidence; `Some(false)` records
uncertainty or possible transformation. It does not establish name binding,
applicability, visibility, existence, or a complete method list. Consumers must
not infer stability from an unknown inventory or from conditional absence.

Rust extraction 0.20.0 supplies this fact after checking header syntax and
attributes on the implementation, ancestors and file. Plain `cfg` only controls
presence; `cfg_attr` and unknown attributes may transform the header. Rust's
classification stays inside its pack. Resolver v83 uses checked stability for
nominal-target and interface-kind exclusions; generic-bound exclusions retain
their stronger declaration checks. The JSON field is nullable under syntax schema
0.13.0 / syntax-analysis-v9. Other producers may supply `None`. Library struct
literals must explicitly supply the new field.
