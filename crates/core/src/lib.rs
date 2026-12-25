mod architecture;
pub use architecture::{
    ARCHITECTURE_SCHEMA_VERSION, ArchitectureError, ArchitectureGroup, apply_architecture_file,
    apply_architecture_to_calls,
};
mod analysis;
mod analyzer;
mod call_flow;
mod call_output;
mod calls;
mod classification;
mod config;
pub use classification::detect_language;
mod dependencies;
mod dependency_cycles;
mod dependency_hierarchy;
mod dependency_html;
mod dependency_output;
mod dependency_query;
mod dependency_view;
mod documentation;
mod error;
mod explorer_shell;
pub mod git_snapshot;
mod graph;
mod inventory;
mod line_counter;
mod lines;
mod report;
mod review;
pub mod review_context;

pub use analysis::{
    AnalysisError, AnalysisOptions, AnalysisSelection, AnalysisTargetKind, AnalyzerRun,
    LanguageAnalysisCounts, RepositoryAnalysis, analyze_repository, analyze_source_files,
};
pub use analyzer::{
    AnalysisDiagnostic, AnalysisFacts, AnalysisInput, AnalysisLevel, AnalyzerCapability,
    AnalyzerDescriptor, CallArgument, CallArgumentShape, CallForm, CallReference,
    CallableMemberInventory, CallableParameter, CallableQualifier, CallableSignature,
    DecisionEvent, DecisionEventKind, DeclarationVisibility, Decorator, DependencyKind,
    DependencyReference, DiagnosticSeverity, DocumentationAudience, DocumentationStatus,
    ExplicitExportName, ExplicitExportStatus, ExplicitExports, FileAnalysis, FileAnalysisStatus,
    GenericDeclaration, GenericParameter, GenericParameterKind, GrammarDescriptor, ImportContext,
    ImportReference, ImportRequirement, ImportScope, ImportUsage, IncludeDelimiter,
    IncludeReference, LanguageAnalyzer, LanguageModule, LanguageModuleKind, Measurement,
    MeasurementConcept, MeasurementDescriptor, MeasurementStatus, ModuleExport, ModuleImport,
    ModuleImportKind, NestingEvent, NestingEventKind, Parameter, ParameterKind, QueryDescriptor,
    ResolutionLevel, SourcePosition, SourceSpan, Symbol, SymbolCompleteness, SymbolDeclaration,
    SymbolDocumentation, SymbolId, SymbolKind, SymbolModifier, SymbolOccurrenceRole,
    TypeImplementation, UsingReference, UsingReferenceKind, WrittenVisibility,
};
pub use call_flow::{CallFlow, CallFlowKind};
pub use call_output::{CallAnalyzerDefinitions, CallJsonReport};
pub use calls::{
    CALL_FAN_IN_DEFINITION_VERSION, CALL_FAN_OUT_DEFINITION_VERSION, CALL_GRAPH_DEFINITION_VERSION,
    CALL_REPORT_SCHEMA_VERSION, CALL_SCC_DEFINITION_VERSION, CallDirection, CallEvidence,
    CallGraphAnalysis, CallGraphCoverage, CallGraphError, CallGraphFilter, CallGraphFilterError,
    CallGraphView, CallGraphViewNode, CallNode, CallNodeMetrics, CallRelation, CallRelationKind,
    CallResolutionOutcome, CallScc, ProjectCallResolution, ProjectLanguageModule, ProjectSymbol,
    ProjectSymbolId, ProjectSymbolLocation, SymbolLinkStatus, SymbolQualification,
    analyze_call_graph, analyze_call_graph_with_modules, call_closure, call_node_name,
    filter_call_graph, render_call_dot, render_call_mermaid, shortest_call_path,
};
pub use dependencies::{
    DEPENDENCY_CYCLE_DEFINITION_VERSION, DEPENDENCY_FAN_IN_DEFINITION_VERSION,
    DEPENDENCY_FAN_OUT_DEFINITION_VERSION, DEPENDENCY_GRAPH_DEFINITION_VERSION,
    DEPENDENCY_SCC_DEFINITION_VERSION, DependencyGraphInputExclusions,
    DependencyResolutionContextCoverage, DependencyResolutionOutcome, DependencyResolverDescriptor,
    DependencyResolverError, DependencyTarget, DependencyTargetKind, DependencyUnitKind,
    InferredDependencyBasis, LocalModule, ModuleId, ProjectDependencyResolution,
    ProjectNamespaceBinding, ResolvedProjectDependencies, UnresolvedDependencyReason,
};
pub use dependency_cycles::{
    DEPENDENCY_CYCLE_EXPLANATION_DEFINITION_VERSION, DependencyCycleExplanation,
    explain_dependency_cycle, explain_dependency_cycles,
};
pub use dependency_hierarchy::{
    DependencyHierarchyGroup, DependencyHierarchyMember, build_dependency_hierarchy,
};
pub use dependency_html::{
    CallHtmlSourceError, DependencyExplorerPresentation, render_call_html,
    render_call_html_with_adapters, render_call_html_with_source, render_dependency_html,
    render_dependency_html_with_presentation, render_dependency_html_with_query,
};
pub use dependency_output::{
    DEPENDENCY_REPORT_SCHEMA_VERSION, DependencyBundleJsonReport, DependencyDirection,
    DependencyEnvironmentReport, DependencyGraphFilter, DependencyGraphFilterError,
    DependencyGraphView, DependencyGraphViewNode, DependencyJsonReport,
    DependencyLanguageJsonReport, DependencyResolverContextReport, DependencyResolverReport,
    UnavailableDependencyLanguage, filter_dependency_graph, render_dependency_dot,
    render_dependency_mermaid,
};
pub use dependency_query::{
    DependencyGraphQuery, DependencyGraphQueryError, DependencyGraphQueryResult,
    DependencyQueryDirection, dependency_query_view, query_dependency_graph,
};
pub use documentation::{
    DOCUMENTATION_COVERAGE_DEFINITION_VERSION, DocumentationCounts, DocumentationCoverage,
    DocumentationCoverageStatus, DocumentationDefinition, DocumentationEligibility,
    DocumentationFileCoverage, DocumentationSymbol, evaluate_documentation_coverage,
};
pub use error::InventoryError;
pub use graph::{
    DependencyGraphAnalysis, DependencyGraphCoverage, DependencyGraphError, DependencyNode,
    DependencyNodeKind, DependencyNodeMetrics, DependencyRelation, DependencyRelationKind,
    DependencyScc, GraphEvidence, analyze_dependency_graph,
};
pub use inventory::{InventoryOptions, inventory_repository, inventory_repository_with_options};
pub use inventory_model::LineCounterDefinition;
pub use line_counter::{FileLineCounter, LineCounterRegistry, LineKind, count_physical_lines};
pub use lines::{LineCounts, RepositoryLineCounts};
pub use report::{
    AnalysisJsonReport, DocumentationJsonReport, ExtensionId, FileCategory, GateJsonReport,
    IgnoredInventory, InventoryDiagnostic, InventoryJsonReport, LanguageId, RepositoryInventory,
    ReviewJsonReport,
};
pub use review::{
    REVIEW_POLICY_DEFINITION_VERSION, REVIEW_POLICY_VERSION, RequiredAction, ReviewCoverage,
    ReviewEvaluation, ReviewException, ReviewFinding, ReviewOptions, ReviewPolicy,
    ReviewPolicyError, ReviewRankingEntry, ReviewStatus, RiskBands, RiskLevel, evaluate_review,
    review_status_code,
};

pub mod process;

mod analysis_model;
mod documentation_model;
mod inventory_model;
mod paths;
mod repository_model;
mod review_model;
mod source_json;
mod source_model;

mod analyzer_registry;
pub use analyzer_registry::{AnalyzerRegistry, AnalyzerRegistryError};

mod dependency_resolver;
pub use dependency_resolver::{
    DependencyResolver, DependencyResolverRegistry, DependencyResolverRegistryError,
};
