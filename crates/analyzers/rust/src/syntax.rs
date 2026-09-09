use codegraide_core::{
    AnalysisDiagnostic, AnalysisFacts, AnalysisInput, CallArgument, CallArgumentShape, CallForm,
    CallReference, CallableParameter, CallableSignature, DecisionEvent, DecisionEventKind,
    Decorator, DependencyReference, DiagnosticSeverity, DocumentationEligibility,
    DocumentationStatus, FileAnalysis, FileAnalysisStatus, ImportContext, ImportReference,
    ImportScope, IncludeDelimiter, IncludeReference, Measurement, MeasurementConcept,
    MeasurementStatus, NestingEvent, NestingEventKind, Parameter, ParameterKind, ResolutionLevel,
    SourcePosition, SourceSpan, Symbol, SymbolCompleteness, SymbolDeclaration, SymbolDocumentation,
    SymbolId, SymbolKind, SymbolModifier, SymbolOccurrenceRole,
};
use tree_sitter::Node;

pub(crate) fn text(n: Node<'_>, source: &[u8]) -> String {
    String::from_utf8_lossy(&source[n.byte_range()]).into_owned()
}
pub(crate) fn span(n: Node<'_>) -> SourceSpan {
    SourceSpan {
        start_byte: n.start_byte(),
        end_byte: n.end_byte(),
        start: SourcePosition {
            line: n.start_position().row + 1,
            column: n.start_position().column + 1,
        },
        end: SourcePosition {
            line: n.end_position().row + 1,
            column: n.end_position().column + 1,
        },
    }
}
pub(crate) fn children(n: Node<'_>) -> Vec<Node<'_>> {
    n.named_children(&mut n.walk()).collect()
}
fn attribute_nodes(n: Node<'_>) -> Vec<Node<'_>> {
    let mut result = vec![];
    let mut previous = n.prev_named_sibling();
    while let Some(p) = previous {
        if p.kind() == "attribute_item" {
            result.push(p);
        } else if !p.kind().ends_with("comment") {
            break;
        }
        previous = p.prev_named_sibling();
    }
    result
}
fn attribute_name(n: Node<'_>, source: &[u8]) -> String {
    n.named_child(0)
        .and_then(|a| a.named_child(0))
        .map(|name| text(name, source))
        .unwrap_or_default()
}
fn cfg_attribute(n: Node<'_>, source: &[u8]) -> bool {
    matches!(attribute_name(n, source).as_str(), "cfg" | "cfg_attr")
}
fn conditional(n: Node<'_>, source: &[u8]) -> bool {
    let mut node = Some(n);
    while let Some(n) = node {
        if attribute_nodes(n).iter().any(|a| cfg_attribute(*a, source)) {
            return true;
        }
        node = n.parent();
    }
    false
}
pub(crate) fn extract(
    input: AnalysisInput<'_>,
    root: Node<'_>,
    documentation: bool,
) -> FileAnalysis {
    let mut e = Extraction {
        source: input.source,
        facts: AnalysisFacts::default(),
        diagnostics: vec![],
        documentation,
    };
    e.visit(root, None, None, "", 0);
    if std::str::from_utf8(input.source).is_err() {
        e.diagnostics.push(AnalysisDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "source-not-utf8".into(),
            message: "Extracted Rust names use lossy UTF-8 decoding".into(),
            span: None,
        });
    }
    if documentation {
        e.facts.documentation_eligibility = Some(DocumentationEligibility {
            is_test: input
                .path
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("tests" | "benches"))),
            symbols: e
                .facts
                .symbols
                .iter()
                .filter(|s| s.kind != SymbolKind::Lambda)
                .map(|s| s.id.clone())
                .collect(),
        });
    }
    FileAnalysis {
        path: input.path.into(),
        status: if root.has_error() || !e.diagnostics.is_empty() {
            FileAnalysisStatus::Partial
        } else {
            FileAnalysisStatus::Successful
        },
        facts: e.facts,
        diagnostics: e.diagnostics,
    }
}
struct Extraction<'a> {
    source: &'a [u8],
    facts: AnalysisFacts,
    diagnostics: Vec<AnalysisDiagnostic>,
    documentation: bool,
}
impl Extraction<'_> {
    fn visit(
        &mut self,
        n: Node<'_>,
        parent: Option<usize>,
        callable: Option<usize>,
        owner: &str,
        depth: usize,
    ) {
        if n.is_error() || n.is_missing() {
            self.diagnostics.push(AnalysisDiagnostic {
                severity: DiagnosticSeverity::Warning,
                code: if n.is_missing() {
                    "missing-syntax"
                } else {
                    "parse-error"
                }
                .into(),
                message: "Rust syntax recovery; affected callable metrics are unavailable".into(),
                span: Some(span(n)),
            });
        }
        if n.kind() == "macro_definition" {
            return;
        }
        if n.kind() == "impl_item" {
            let ty = n
                .child_by_field_name("type")
                .map(|n| text(n, self.source))
                .unwrap_or_default();
            let ty = ty.split('<').next().unwrap_or(&ty);
            let name = match n.child_by_field_name("trait") {
                Some(tr) => format!("<{ty} as {}>", text(tr, self.source)),
                None => ty.to_owned(),
            };
            let qualified = qualify(owner, &name);
            if let Some(body) = n.child_by_field_name("body") {
                self.visit(body, parent, None, &qualified, 0);
            }
            return;
        }
        let kind = match n.kind() {
            "function_item" | "function_signature_item" => Some(
                if n.parent()
                    .and_then(|p| p.parent())
                    .is_some_and(|p| matches!(p.kind(), "impl_item" | "trait_item"))
                {
                    SymbolKind::Method
                } else {
                    SymbolKind::Function
                },
            ),
            "closure_expression" => Some(SymbolKind::Lambda),
            "mod_item" => Some(SymbolKind::Module),
            "struct_item" => Some(SymbolKind::Struct),
            "enum_item" => Some(SymbolKind::Enum),
            "trait_item" => Some(SymbolKind::Trait),
            "union_item" => Some(SymbolKind::Union),
            "type_item" => Some(SymbolKind::TypeAlias),
            _ => None,
        };
        if let Some(kind) = kind {
            let name_node = n.child_by_field_name("name");
            let name = name_node.map(|n| text(n, self.source)).unwrap_or_else(|| {
                format!(
                    "<closure@{}:{}>",
                    n.start_position().row + 1,
                    n.start_position().column + 1
                )
            });
            let qualified = qualify(owner, &name);
            let body = n.child_by_field_name("body");
            let is_callable = matches!(
                kind,
                SymbolKind::Function | SymbolKind::Method | SymbolKind::Lambda
            );
            let signature = is_callable.then(|| signature(n, self.source));
            if n.kind() == "function_signature_item" {
                self.facts.declarations.push(SymbolDeclaration {
                    parent_id: parent.map(|i| self.facts.symbols[i].id.clone()),
                    kind,
                    name,
                    qualified_name: qualified,
                    role: SymbolOccurrenceRole::Declaration,
                    span: span(n),
                    name_span: name_node.map(span),
                    completeness: completeness(n),
                    callable_signature: signature,
                });
                return;
            }
            let id = SymbolId::new(format!("rust:{}:{}", n.start_byte(), qualified));
            let mut modifiers = std::collections::BTreeSet::new();
            if children(n).iter().any(|c| {
                c.kind() == "function_modifiers"
                    && text(*c, self.source)
                        .split_whitespace()
                        .any(|s| s == "async")
            }) {
                modifiers.insert(SymbolModifier::Async);
            }
            let index = self.facts.symbols.len();
            self.facts.symbols.push(Symbol {
                id: id.clone(),
                parent_id: parent.map(|i| self.facts.symbols[i].id.clone()),
                kind,
                direct_declaration: true,
                name,
                qualified_name: qualified.clone(),
                span: span(n),
                body_span: body.map(span),
                name_span: name_node.map(span),
                completeness: completeness(n),
                modifiers,
                parameters: signature
                    .as_ref()
                    .map(|s| {
                        s.parameters
                            .iter()
                            .map(|p| Parameter {
                                name: p.name.clone().unwrap_or_default(),
                                kind: ParameterKind::PositionalOnly,
                                span: p.span,
                                has_default: false,
                                has_annotation: p.type_spelling.is_some(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                decorators: attribute_nodes(n)
                    .into_iter()
                    .map(|a| Decorator {
                        expression: text(a, self.source),
                        span: span(a),
                    })
                    .collect(),
                callable_signature: signature,
                documentation: self.documentation.then(|| documentation(n, self.source)),
                nesting_events: vec![],
                decision_events: vec![],
                measurements: vec![],
            });
            if n.kind() == "mod_item" && body.is_none() {
                let path_attribute = attribute_nodes(n)
                    .into_iter()
                    .find(|a| attribute_name(*a, self.source) == "path");
                let path = path_attribute
                    .and_then(|a| a.named_child(0))
                    .and_then(|a| a.child_by_field_name("value"))
                    .and_then(|value| {
                        if !matches!(value.kind(), "string_literal" | "raw_string_literal") {
                            return None;
                        }
                        let spelling = text(value, self.source);
                        let first = spelling.find('"')?;
                        let last = spelling.rfind('"')?;
                        (last > first).then(|| spelling[first + 1..last].to_owned())
                    });
                self.facts
                    .dependencies
                    .push(DependencyReference::Include(IncludeReference {
                        target: path.unwrap_or_else(|| self.facts.symbols[index].name.clone()),
                        delimiter: if path_attribute.is_some() {
                            IncludeDelimiter::Quote
                        } else {
                            IncludeDelimiter::Angle
                        },
                        conditional: conditional(n, self.source),
                        resolution: ResolutionLevel::Syntactic,
                        enclosing_symbol: parent.map(|i| self.facts.symbols[i].id.clone()),
                        span: span(n),
                    }));
            }
            if let Some(body) = body {
                self.visit(
                    body,
                    Some(index),
                    if is_callable { Some(index) } else { None },
                    &qualified,
                    0,
                );
                if is_callable {
                    self.facts
                        .call_flows
                        .insert(id, crate::flow::extract(body, self.source));
                    self.measure(index, n, body);
                }
            }
            return;
        }
        if n.kind() == "use_declaration" {
            if let Some(argument) = n.child_by_field_name("argument") {
                self.imports(
                    argument,
                    "",
                    parent,
                    callable.is_some(),
                    conditional(n, self.source),
                );
            }
            return;
        }
        if n.kind() == "extern_crate_declaration" {
            if let Some(name) = n.child_by_field_name("name") {
                self.imports(name, "", parent, false, conditional(n, self.source));
            }
            return;
        }
        if matches!(
            n.kind(),
            "call_expression" | "macro_invocation" | "struct_expression"
        ) {
            self.call(n, callable);
        }
        if n.kind() == "macro_invocation" {
            return;
        }
        let nesting = match n.kind() {
            "if_expression" => Some(NestingEventKind::Conditional),
            "for_expression" | "while_expression" | "loop_expression" => {
                Some(NestingEventKind::Loop)
            }
            "match_expression" => Some(NestingEventKind::Match),
            _ => None,
        };
        let else_if =
            n.kind() == "if_expression" && n.parent().is_some_and(|p| p.kind() == "else_clause");
        let next_depth = depth + usize::from(nesting.is_some() && !else_if);
        if let Some(i) = callable {
            if n.kind() == "let_chain" {
                for operator in n
                    .children(&mut n.walk())
                    .filter(|child| child.kind() == "&&")
                {
                    self.facts.symbols[i].decision_events.push(DecisionEvent {
                        kind: DecisionEventKind::BooleanShortCircuit,
                        span: span(operator),
                    });
                }
            }
            let decision = match n.kind() {
                "if_expression" => Some(DecisionEventKind::Conditional),
                "let_declaration" if n.child_by_field_name("alternative").is_some() => {
                    Some(DecisionEventKind::Conditional)
                }
                "while_expression" | "for_expression" => Some(DecisionEventKind::Loop),
                "match_arm"
                    if n.child_by_field_name("pattern")
                        .is_some_and(|p| text(p, self.source).trim() != "_") =>
                {
                    Some(DecisionEventKind::PatternBranch)
                }
                "match_pattern" if n.child_by_field_name("condition").is_some() => {
                    Some(DecisionEventKind::MatchGuard)
                }
                "binary_expression"
                    if n.child_by_field_name("operator")
                        .is_some_and(|p| matches!(text(p, self.source).as_str(), "&&" | "||")) =>
                {
                    Some(DecisionEventKind::BooleanShortCircuit)
                }
                "try_expression" => Some(DecisionEventKind::ConditionalExpression),
                _ => None,
            };
            if let Some(kind) = decision {
                self.facts.symbols[i].decision_events.push(DecisionEvent {
                    kind,
                    span: span(n),
                });
            }
            if let Some(kind) = nesting {
                self.facts.symbols[i].nesting_events.push(NestingEvent {
                    kind,
                    depth: next_depth,
                    span: span(n),
                });
            }
        }
        for child in children(n) {
            self.visit(child, parent, callable, owner, next_depth);
        }
    }
    fn imports(
        &mut self,
        n: Node<'_>,
        prefix: &str,
        parent: Option<usize>,
        local: bool,
        conditional: bool,
    ) {
        match n.kind() {
            "scoped_use_list" => {
                let path = n
                    .child_by_field_name("path")
                    .map(|p| text(p, self.source))
                    .unwrap_or_default();
                let prefix = qualify(prefix, &path);
                if let Some(list) = n.child_by_field_name("list") {
                    self.imports(list, &prefix, parent, local, conditional);
                }
            }
            "use_list" => {
                for child in children(n) {
                    self.imports(child, prefix, parent, local, conditional);
                }
            }
            _ => {
                let path = if n.kind() == "use_as_clause" {
                    n.child_by_field_name("path").unwrap_or(n)
                } else {
                    n
                };
                let spelling = text(path, self.source);
                let wildcard = n.kind() == "use_wildcard";
                let full = if spelling == "self" && !prefix.is_empty() {
                    prefix.to_owned()
                } else {
                    qualify(
                        prefix,
                        spelling.trim_end_matches("::*").trim_end_matches('*'),
                    )
                };
                self.facts
                    .dependencies
                    .push(DependencyReference::Import(ImportReference {
                        module: Some(full),
                        imported_name: None,
                        alias: n.child_by_field_name("alias").map(|a| text(a, self.source)),
                        relative_level: 0,
                        wildcard,
                        resolution: ResolutionLevel::Syntactic,
                        enclosing_symbol: parent.map(|i| self.facts.symbols[i].id.clone()),
                        context: ImportContext {
                            scope: if local {
                                ImportScope::Callable
                            } else {
                                ImportScope::Module
                            },
                            conditional,
                            ..Default::default()
                        },
                        span: span(n),
                    }));
            }
        }
    }
    fn call(&mut self, n: Node<'_>, callable: Option<usize>) {
        let mut function = n
            .child_by_field_name("function")
            .or_else(|| n.child_by_field_name("macro"))
            .or_else(|| n.child_by_field_name("name"))
            .unwrap_or(n);
        if function.kind() == "generic_function" {
            function = function.child_by_field_name("function").unwrap_or(function);
        }
        let member = function.kind() == "field_expression";
        let receiver = member
            .then(|| {
                function
                    .child_by_field_name("value")
                    .map(|v| text(v, self.source))
            })
            .flatten();
        let callee = text(function, self.source);
        let shadowed = shadowed(n, &callee, self.source);
        let receiver_type_hint = receiver
            .as_deref()
            .and_then(|name| binding_type(n, name, self.source));
        let args = n
            .child_by_field_name("arguments")
            .map(children)
            .unwrap_or_default();
        self.facts.calls.push(CallReference {
            expression: text(n, self.source),
            components: callee
                .split(if member { "." } else { "::" })
                .map(str::to_owned)
                .collect(),
            callee,
            enclosing_symbol: callable.map(|i| self.facts.symbols[i].id.clone()),
            arguments: CallArgumentShape {
                positional: args.len(),
                keywords: vec![],
                has_star_args: false,
                has_star_kwargs: false,
            },
            argument_details: args
                .iter()
                .map(|a| CallArgument {
                    expression: text(*a, self.source),
                    type_hint: None,
                    span: span(*a),
                })
                .collect(),
            form: if n.kind() == "macro_invocation" {
                CallForm::Unknown
            } else if n.kind() == "struct_expression" {
                CallForm::Constructor
            } else if member {
                CallForm::Member
            } else if function.kind() == "scoped_identifier" {
                CallForm::Qualified
            } else if function.kind() == "identifier" && !shadowed {
                CallForm::Free
            } else {
                CallForm::Functor
            },
            receiver,
            receiver_type_hint,
            span: span(n),
            syntax_complete: !n.has_error(),
            preprocessing_uncertain: conditional(n, self.source) || n.kind() == "macro_invocation",
        });
    }
    fn measure(&mut self, index: usize, node: Node<'_>, body: Node<'_>) {
        let unavailable = node.has_error() || contains_cfg(body, self.source);
        let s = &mut self.facts.symbols[index];
        let values = [
            lines(s.span),
            lines(span(body)),
            s.parameters.len() as u64,
            s.parameters.iter().filter(|p| p.name != "self").count() as u64,
            1 + s.decision_events.len() as u64,
            s.nesting_events
                .iter()
                .map(|e| e.depth as u64)
                .max()
                .unwrap_or(0),
        ];
        s.measurements = super::metric_specs().into_iter().zip(values).map(|((concept, id, unit), value)| {
            let unknown = unavailable && matches!(concept, MeasurementConcept::CyclomaticComplexity | MeasurementConcept::MaxControlFlowNesting);
            Measurement { id: id.into(), definition_version: format!("{id}-v1"), unit: unit.into(), status: if unknown { MeasurementStatus::Unavailable } else { MeasurementStatus::Measured }, value: (!unknown).then_some(value), reason: unknown.then(|| "Recovered syntax or conditional body attributes; active control flow is unknown".into()) }
        }).collect();
    }
}
fn contains_cfg(n: Node<'_>, source: &[u8]) -> bool {
    if matches!(
        n.kind(),
        "closure_expression" | "function_item" | "macro_definition" | "macro_invocation"
    ) {
        return false;
    }
    (n.kind() == "attribute_item" && cfg_attribute(n, source))
        || children(n).iter().any(|n| contains_cfg(*n, source))
}
fn lines(s: SourceSpan) -> u64 {
    (s.end.line - s.start.line + usize::from(s.end.column > 1)).max(1) as u64
}
fn completeness(n: Node<'_>) -> SymbolCompleteness {
    if n.has_error() {
        SymbolCompleteness::Partial
    } else {
        SymbolCompleteness::Complete
    }
}
pub(crate) fn qualify(owner: &str, name: &str) -> String {
    if owner.is_empty() {
        name.into()
    } else if name.is_empty() {
        owner.into()
    } else {
        format!("{owner}::{name}")
    }
}
fn signature(n: Node<'_>, source: &[u8]) -> CallableSignature {
    let parameters = n
        .child_by_field_name("parameters")
        .map(children)
        .unwrap_or_default()
        .iter()
        .filter(|p| !p.kind().ends_with("comment"))
        .map(|p| CallableParameter {
            name: if p.kind() == "self_parameter" {
                Some("self".into())
            } else {
                p.child_by_field_name("pattern")
                    .map(|p| text(p, source))
                    .or_else(|| (p.kind() == "identifier").then(|| text(*p, source)))
            },
            type_spelling: if p.kind() == "self_parameter" {
                Some(text(*p, source))
            } else {
                p.child_by_field_name("type").map(|p| text(p, source))
            },
            has_default: false,
            variadic: p.kind() == "variadic_parameter",
            span: span(*p),
        })
        .collect();
    let end = n
        .child_by_field_name("body")
        .map_or(n.end_byte(), |b| b.start_byte());
    let display = String::from_utf8_lossy(&source[n.start_byte()..end])
        .trim()
        .trim_end_matches(';')
        .to_owned();
    CallableSignature {
        normalized_key: display.split_whitespace().collect::<Vec<_>>().join(" "),
        display,
        return_type: n
            .child_by_field_name("return_type")
            .map(|n| text(n, source)),
        parameters,
        qualifiers: Default::default(),
        template_parameter_count: n
            .child_by_field_name("type_parameters")
            .map_or(0, |p| p.named_child_count()),
        virtual_dispatch: false,
    }
}
fn documentation(n: Node<'_>, source: &[u8]) -> SymbolDocumentation {
    let mut previous = n.prev_named_sibling();
    while let Some(p) = previous {
        let spelling = text(p, source);
        if (spelling.starts_with("///") && !spelling.starts_with("////"))
            || (spelling.starts_with("/**") && !spelling.starts_with("/***"))
            || (p.kind() == "attribute_item"
                && attribute_name(p, source) == "doc"
                && p.named_child(0)
                    .and_then(|a| a.child_by_field_name("value"))
                    .is_some_and(|v| {
                        matches!(v.kind(), "string_literal" | "raw_string_literal")
                            && !text(v, source).trim_matches('"').trim().is_empty()
                    }))
        {
            return SymbolDocumentation {
                status: DocumentationStatus::Documented,
                span: Some(span(p)),
                reason: None,
            };
        }
        if p.kind() != "attribute_item" && !p.kind().ends_with("comment") {
            break;
        }
        previous = p.prev_named_sibling();
    }
    SymbolDocumentation {
        status: if n.has_error() {
            DocumentationStatus::Unavailable
        } else {
            DocumentationStatus::Missing
        },
        span: None,
        reason: n.has_error().then(|| "Recovered syntax".into()),
    }
}

fn shadowed(call: Node<'_>, name: &str, source: &[u8]) -> bool {
    local_binding(call, name, source).is_some()
}
fn pattern_binds(n: Node<'_>, name: &str, source: &[u8]) -> bool {
    n.child_by_field_name("pattern").is_some_and(|pattern| {
        text(pattern, source)
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|p| p == name)
    })
}
fn local_binding<'a>(call: Node<'a>, name: &str, source: &[u8]) -> Option<Node<'a>> {
    let mut node = call;
    while let Some(parent) = node.parent() {
        if parent.kind() == "block" {
            if let Some(binding) = children(parent).into_iter().rev().find(|n| {
                n.start_byte() < node.start_byte()
                    && n.kind() == "let_declaration"
                    && pattern_binds(*n, name, source)
            }) {
                return Some(binding);
            }
        }
        if matches!(parent.kind(), "for_expression" | "match_arm")
            && pattern_binds(parent, name, source)
        {
            return Some(parent);
        }
        if matches!(parent.kind(), "function_item" | "closure_expression") {
            break;
        }
        node = parent;
    }
    None
}
// Only written annotations are hints; constructor return types and assignments
// need semantic analysis and are deliberately not inferred here.
fn binding_type(call: Node<'_>, name: &str, source: &[u8]) -> Option<String> {
    let binding = local_binding(call, name, source)?;
    if binding
        .child_by_field_name("pattern")
        .is_some_and(|p| text(p, source) == name)
    {
        binding
            .child_by_field_name("type")
            .map(|ty| text(ty, source))
    } else {
        None
    }
}
