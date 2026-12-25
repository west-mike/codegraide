//! Rust syntax facts and conservative project resolution. No compiler is executed.
mod lines;
pub use lines::{LINE_COUNTER_ID, LINE_COUNTER_VERSION, count_lines};
mod associated;
mod attributes;
mod bindings;
mod calls;
mod cargo;
mod cargo_targets;
mod exports;
mod external_candidates;
mod flow;
mod implementation_index;
mod implementation_patterns;
mod imported_items;
mod imports;
mod local_imports;
mod method_candidates;
mod module_attributes;
mod modules;
mod names;
mod namespaces;
mod nodes;
mod nominal;
mod paths;
mod prelude;
mod project;
mod receivers;
mod scopes;
mod standard_members;
mod symbol_index;
mod syntax;
mod test_attributes;
mod trait_defaults;
mod trait_visibility;
mod type_applications;
mod type_properties;
pub use calls::{RustCallResolution, resolve_rust_calls};
pub use project::{
    RustDependencyResolver, resolve_rust_dependencies, resolve_rust_snapshot_dependencies,
};

use codegraide_core::{
    AnalysisDiagnostic, AnalysisFacts, AnalysisInput, AnalysisLevel, AnalyzerCapability,
    AnalyzerDescriptor, DiagnosticSeverity, DocumentationDefinition, FileAnalysis,
    FileAnalysisStatus, GrammarDescriptor, LanguageAnalyzer, LanguageId, MeasurementConcept,
    MeasurementDescriptor, QueryDescriptor,
};
use tree_sitter::Parser;

pub struct RustAnalyzer {
    descriptor: AnalyzerDescriptor,
    parser: Parser,
    documentation: bool,
}

impl RustAnalyzer {
    pub fn new() -> Result<Self, tree_sitter::LanguageError> {
        Self::build(true)
    }
    pub fn without_documentation() -> Result<Self, tree_sitter::LanguageError> {
        Self::build(false)
    }
    fn build(documentation: bool) -> Result<Self, tree_sitter::LanguageError> {
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_rust::LANGUAGE.into())?;
        let mut capabilities = [
            AnalyzerCapability::Parse,
            AnalyzerCapability::Symbols,
            AnalyzerCapability::DependencyReferences,
            AnalyzerCapability::CallReferences,
            AnalyzerCapability::DecisionEvents,
            AnalyzerCapability::NestingEvents,
            AnalyzerCapability::Measurements,
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
        if documentation {
            capabilities.insert(AnalyzerCapability::Documentation);
        }
        let descriptor = AnalyzerDescriptor {
            id: "rust-tree-sitter".into(), language: LanguageId::new("rust"), version: "0.23.0".into(),
            level: AnalysisLevel::Syntax, capabilities,
            documentation: documentation.then_some(DocumentationDefinition {
                metric_id: "rust-documentation-coverage", version: "rust-documentation-coverage-v3",
                display_name: "Rust documentation coverage",
            }),
            grammar: Some(GrammarDescriptor { name: "tree-sitter-rust".into(), version: "0.24.0".into() }),
            queries: ["symbols", "imports", "calls", "control-flow", "type-aliases", "source-context", "scopes", "implementations", "generic-declarations", "visibility"].iter().map(|name| QueryDescriptor {
                name: (*name).into(), version: format!("rust-{name}-v{}", match *name { "calls" => 8, "type-aliases" => 3, "implementations" | "generic-declarations" => 2, "symbols" | "imports" => 2, _ => 1 }),
            }).collect(),
            measurements: metric_specs().into_iter().map(|(concept, id, unit)| MeasurementDescriptor {
                concept, id: id.into(), definition_version: format!("{id}-v1"), unit: unit.into(),
            }).collect(),
            limitations: vec![
                "Written Rust syntax only: no macro expansion, type checking, trait dispatch, build scripts, generated modules, or cfg evaluation. Macro bodies are opaque and macro calls remain unavailable.".into(),
                "Complexity counts written decisions including ?; conditional attributes inside a callable and recovered syntax make control-flow measurements unavailable.".into(),
                "Project resolution uses Cargo manifests and written modules without executing Cargo. Dynamic method dispatch and inferred receiver types remain uncertain.".into(),
            ],
        };
        Ok(Self {
            parser,
            documentation,
            descriptor,
        })
    }
}
impl LanguageAnalyzer for RustAnalyzer {
    fn descriptor(&self) -> &AnalyzerDescriptor {
        &self.descriptor
    }
    fn analyze(&mut self, input: AnalysisInput<'_>) -> FileAnalysis {
        match self.parser.parse(input.source, None) {
            Some(tree) => syntax::extract(input, tree.root_node(), self.documentation),
            None => FileAnalysis {
                path: input.path.into(),
                status: FileAnalysisStatus::Failed,
                facts: AnalysisFacts::default(),
                diagnostics: vec![AnalysisDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    code: "parse-failed".into(),
                    message: "Rust parser did not produce a syntax tree".into(),
                    span: None,
                }],
            },
        }
    }
}
pub(crate) fn metric_specs() -> [(MeasurementConcept, &'static str, &'static str); 6] {
    [
        (
            MeasurementConcept::DeclarationPhysicalLines,
            "rust-declaration-physical-lines",
            "lines",
        ),
        (
            MeasurementConcept::BodyPhysicalLines,
            "rust-body-physical-lines",
            "lines",
        ),
        (
            MeasurementConcept::DeclaredParameterCount,
            "rust-declared-parameter-count",
            "parameters",
        ),
        (
            MeasurementConcept::CallerParameterCount,
            "rust-caller-parameter-count",
            "parameters",
        ),
        (
            MeasurementConcept::CyclomaticComplexity,
            "rust-cyclomatic-complexity",
            "score",
        ),
        (
            MeasurementConcept::MaxControlFlowNesting,
            "rust-max-control-flow-nesting",
            "levels",
        ),
    ]
}

/// Definition versions produced by this analyzer and its written-call resolver.
pub const CALL_DEFINITIONS: codegraide_core::CallAnalyzerDefinitions =
    codegraide_core::CallAnalyzerDefinitions {
        symbol_index: Some("rust-symbol-index-v2"),
        declaration_definition_linking: None,
        call_references: Some("rust-calls-v10"),
        call_resolution: Some("rust-call-resolution-v93"),
        modules: None,
    };
