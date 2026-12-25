use crate::bindings::{binding_type, generic_type_parameter, local_binding};
use crate::nodes::{children, span, text};
use crate::paths::qualify;
use codegraide_core::{
    AnalysisDiagnostic, AnalysisFacts, AnalysisInput, CallArgument, CallArgumentShape, CallForm,
    CallReference, CallableParameter, CallableSignature, DecisionEvent, DecisionEventKind,
    Decorator, DependencyReference, DiagnosticSeverity, DocumentationEligibility,
    DocumentationStatus, FileAnalysis, FileAnalysisStatus, ImportContext, ImportReference,
    ImportScope, IncludeDelimiter, IncludeReference, Measurement, MeasurementConcept,
    MeasurementStatus, NestingEvent, NestingEventKind, Parameter, ParameterKind, ResolutionLevel,
    SourceSpan, Symbol, SymbolCompleteness, SymbolDeclaration, SymbolDocumentation, SymbolId,
    SymbolKind, SymbolModifier, SymbolOccurrenceRole,
};
use tree_sitter::Node;

// Method enumeration is independent of implementation header applicability.
// Transforming attributes and macros may alter members; diagnostic-only lint
// attributes do not change the written inventory.
fn callable_members(n: Node<'_>, source: &[u8]) -> Option<Vec<String>> {
    if n.has_error()
        || conditional(n, source)
        || attribute_nodes(n)
            .iter()
            .any(|attribute| !crate::attributes::is_lint(&text(*attribute, source)))
    {
        return None;
    }
    if n.kind() == "trait_item" && n.child_by_field_name("bounds").is_some() {
        return None;
    }
    let body = n.child_by_field_name("body")?;
    let mut methods = Vec::new();
    for member in children(body) {
        match member.kind() {
            "function_item" | "function_signature_item" => {
                methods.push(text(member.child_by_field_name("name")?, source))
            }
            "attribute_item" if crate::attributes::is_lint(&text(member, source)) => {}
            "const_item" | "type_item" | "line_comment" | "block_comment" | "empty_statement" => {}
            _ => return None,
        }
    }
    Some(methods)
}

// Identity evidence is independent of whether cfg retains the implementation
// and whether macros/attributes inside its body allow complete enumeration.
fn implementation_header_stable(n: Node<'_>, source: &[u8]) -> bool {
    if n.has_error() {
        return false;
    }
    let mut header = children(n);
    header.retain(|child| Some(*child) != n.child_by_field_name("body"));
    while let Some(part) = header.pop() {
        if matches!(
            part.kind(),
            "macro_invocation" | "attribute_item" | "inner_attribute_item"
        ) {
            return false;
        }
        header.extend(children(part));
    }
    let mut context = Some(n);
    while let Some(node) = context {
        if node.has_error() {
            return false;
        }
        let inner = children(node)
            .into_iter()
            .chain(
                node.child_by_field_name("body")
                    .map(children)
                    .unwrap_or_default(),
            )
            .filter(|child| child.kind() == "inner_attribute_item");
        if attribute_nodes(node)
            .into_iter()
            .chain(inner)
            .any(|attribute| {
                !crate::attributes::is_lint(&text(attribute, source))
                    && !crate::attributes::is_prelude_control(&text(attribute, source))
                    && attribute_name(attribute, source) != "cfg"
            })
        {
            return false;
        }
        context = node.parent();
    }
    true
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
        .map(|name| {
            let spelling = text(name, source);
            spelling.strip_prefix("r#").unwrap_or(&spelling).to_owned()
        })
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
// A call's written body may be replaced independently of its selected target.
// Normalize that source uncertainty before any language-specific lookup runs.
fn call_requires_preprocessing(n: Node<'_>, source: &[u8]) -> bool {
    if n.kind() == "macro_invocation" {
        return true;
    }
    let mut context = Some(n);
    let mut test_body = false;
    while let Some(node) = context {
        let outer = attribute_nodes(node);
        // Only module-level functions participate in the built-in test harness.
        // A closure inside the body inherits this check. Attributes on the
        // closure or on individual expressions are checked independently.
        let test = node.kind() == "function_item"
            && node.parent().is_some_and(|parent| {
                parent.kind() == "source_file"
                    || parent
                        .parent()
                        .is_some_and(|owner| owner.kind() == "mod_item")
            })
            && outer
                .iter()
                .any(|a| crate::attributes::bare_test(&text(*a, source)));
        test_body |= test;
        let inner = children(node)
            .into_iter()
            .filter(|child| child.kind() == "inner_attribute_item");
        for attribute in outer.into_iter().chain(inner) {
            let expression = text(attribute, source);
            if test && crate::attributes::bare_test(&expression) {
                continue;
            }
            // cfg(test) selects the whole test, without replacing its body.
            if test_body && (test || node.kind() == "mod_item") && expression == "#[cfg(test)]" {
                continue;
            }
            if !call_attribute_preserves_source(attribute, source, &expression) {
                return true;
            }
        }
        context = node.parent();
    }
    false
}

// Module paths select source ownership, which module resolution checks separately.
// A checked literal path does not rewrite the body collected from that source.
fn call_attribute_preserves_source(attribute: Node<'_>, source: &[u8], expression: &str) -> bool {
    crate::attributes::preserves_definition(expression)
        || (attribute_name(attribute, source) == "path"
            && crate::module_attributes::module_path(std::iter::once(expression))
                .is_ok_and(|path| path.is_some()))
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
    e.facts.file_attributes = children(root)
        .into_iter()
        .filter(|n| n.kind() == "inner_attribute_item")
        .map(|n| Decorator {
            expression: text(n, input.source),
            span: span(n),
        })
        .collect();
    e.visit(root, None, None, "", 0);
    crate::test_attributes::mark_named_imports(&mut e.facts);
    if std::str::from_utf8(input.source).is_err() {
        e.diagnostics.push(AnalysisDiagnostic {
            severity: DiagnosticSeverity::Warning,
            code: "source-not-utf8".into(),
            message: "Extracted Rust names use lossy UTF-8 decoding".into(),
            span: None,
        });
    }
    if documentation {
        let test_file = input
            .path
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("tests" | "benches")));
        e.facts.documentation_eligibility = Some(DocumentationEligibility {
            audiences: e
                .facts
                .symbols
                .iter()
                .map(|symbol| {
                    let node = root
                        .descendant_for_byte_range(symbol.span.start_byte, symbol.span.end_byte);
                    let mut ancestor = node;
                    let mut test = test_file
                        || symbol
                            .qualified_name
                            .split("::")
                            .any(|part| part == "tests");
                    while let Some(current) = ancestor {
                        test |= attribute_nodes(current).iter().any(|attribute| {
                            let text = text(*attribute, input.source)
                                .split_whitespace()
                                .collect::<String>();
                            text == "#[test]" || text.contains("cfg(test)")
                        });
                        ancestor = current.parent();
                    }
                    let public = node.is_some_and(|mut node| {
                        if symbol.kind == SymbolKind::EnumVariant {
                            while node.kind() != "enum_item" {
                                let Some(parent) = node.parent() else { break };
                                node = parent;
                            }
                        }
                        children(node).iter().any(|child| {
                            child.kind() == "visibility_modifier"
                                && text(*child, input.source) == "pub"
                        })
                    });
                    (
                        symbol.id.clone(),
                        if test {
                            codegraide_core::DocumentationAudience::Test
                        } else if public {
                            codegraide_core::DocumentationAudience::Public
                        } else {
                            codegraide_core::DocumentationAudience::Internal
                        },
                    )
                })
                .collect(),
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
        self.record_node_evidence(n);
        if n.kind() == "macro_definition" {
            return;
        }
        if n.kind() == "impl_item" {
            self.visit_implementation(n, parent, owner);
            return;
        }
        if let Some(kind) = item_kind(n) {
            self.visit_item(n, parent, owner, kind);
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
            self.imports(
                n,
                "",
                parent,
                callable.is_some(),
                conditional(n, self.source),
            );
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
        let next_depth = self.record_control_flow(n, callable, depth);
        for child in children(n) {
            self.visit(child, parent, callable, owner, next_depth);
        }
    }
    // Record syntax and visibility evidence even for nodes whose children we skip.
    fn record_node_evidence(&mut self, n: Node<'_>) {
        if let Some(visibility) = declaration_visibility(n, self.source) {
            self.facts.declaration_visibility.push(visibility);
        }
        if n.kind() == "trait_item" {
            self.facts
                .callable_member_inventories
                .push(codegraide_core::CallableMemberInventory {
                    span: span(n),
                    names: callable_members(n, self.source),
                });
        }
        if n.kind() == "block" {
            self.facts.lexical_scopes.push(span(n));
        }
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
    }
    fn visit_implementation(&mut self, n: Node<'_>, parent: Option<usize>, owner: &str) {
        self.facts
            .type_implementations
            .push(codegraide_core::TypeImplementation {
                header_stable: Some(implementation_header_stable(n, self.source)),
                declared_methods: callable_members(n, self.source),
                target: n
                    .child_by_field_name("type")
                    .map(|ty| text(ty, self.source))
                    .unwrap_or_default(),
                interface: n
                    .child_by_field_name("trait")
                    .map(|interface| text(interface, self.source)),
                parameters: n
                    .child_by_field_name("type_parameters")
                    .map(children)
                    .unwrap_or_default()
                    .iter()
                    .map(|parameter| text(*parameter, self.source))
                    .collect(),
                constraints: children(n)
                    .iter()
                    .find(|child| child.kind() == "where_clause")
                    .map(|clause| text(*clause, self.source)),
                span: span(n),
                complete: !n.has_error() && !conditional(n, self.source),
            });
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
    }

    // Register one lexical item and give its body an independent callable scope.
    fn visit_item(&mut self, n: Node<'_>, parent: Option<usize>, owner: &str, kind: SymbolKind) {
        let name_node = n.child_by_field_name("name");
        let name = name_node.map(|n| text(n, self.source)).unwrap_or_else(|| {
            format!(
                "<closure@{}:{}>",
                n.start_position().row + 1,
                n.start_position().column + 1
            )
        });
        let qualified = qualify(owner, &name);
        if kind == SymbolKind::TypeAlias {
            if let Some(target) = n.child_by_field_name("type") {
                self.facts
                    .using_references
                    .push(codegraide_core::UsingReference {
                        kind: codegraide_core::UsingReferenceKind::Alias,
                        target: text(target, self.source),
                        alias: Some(qualified.clone()),
                        span: span(n),
                        complete: !n.has_error()
                            && !conditional(n, self.source)
                            && nominal_alias_scope(n),
                    });
            }
        }
        if let Some(declaration) = generic_declaration(n, self.source) {
            self.facts.generic_declarations.push(declaration);
        }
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
                .chain(body.into_iter().flat_map(children).filter(|child| {
                    kind == SymbolKind::Module && child.kind() == "inner_attribute_item"
                }))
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
            let path = crate::module_attributes::module_path(
                self.facts.symbols[index]
                    .decorators
                    .iter()
                    .map(|attribute| attribute.expression.as_str()),
            );
            if let Err(reason) = &path {
                self.diagnostics.push(AnalysisDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    code: "unsupported-module-path".into(),
                    message: (*reason).into(),
                    span: Some(span(n)),
                });
            }
            // Preserve the written module name if path evidence cannot be decoded.
            // Project lookup validates the attribute before selecting any source.
            let path = path.unwrap_or(None);
            let delimiter = if path.is_some() {
                IncludeDelimiter::Quote
            } else {
                IncludeDelimiter::Angle
            };
            self.facts
                .dependencies
                .push(DependencyReference::Include(IncludeReference {
                    target: path.unwrap_or_else(|| self.facts.symbols[index].name.clone()),
                    delimiter,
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
    }

    fn record_control_flow(&mut self, n: Node<'_>, callable: Option<usize>, depth: usize) -> usize {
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
        next_depth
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
                let path = if n.kind() == "extern_crate_declaration" {
                    n.child_by_field_name("name").unwrap_or(n)
                } else if n.kind() == "use_as_clause" {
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
        let shadowed = local_binding(n, &callee, self.source).is_some();
        let receiver_annotation = receiver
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
            } else if function.kind() == "scoped_identifier"
                && generic_type_parameter(
                    n,
                    text(function, self.source)
                        .split("::")
                        .next()
                        .unwrap_or_default(),
                    self.source,
                )
            {
                CallForm::Functor
            } else if function.kind() == "scoped_identifier" {
                CallForm::Qualified
            } else if function.kind() == "identifier" && !shadowed {
                CallForm::Free
            } else {
                CallForm::Functor
            },
            receiver,
            receiver_type_hint: receiver_annotation
                .as_ref()
                .map(|evidence| evidence.nominal.clone()),
            receiver_binding_mutable: receiver_annotation
                .as_ref()
                .and_then(|evidence| evidence.mutable),
            receiver_type_spelling: receiver_annotation
                .as_ref()
                .map(|evidence| evidence.spelling.clone()),
            receiver_type_span: receiver_annotation.map(|evidence| evidence.span),
            span: span(n),
            syntax_complete: !n.has_error(),
            preprocessing_uncertain: call_requires_preprocessing(n, self.source),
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

fn nominal_alias_scope(mut node: Node<'_>) -> bool {
    let alias = node;
    loop {
        let unsupported_parameters =
            node.child_by_field_name("type_parameters")
                .is_some_and(|parameters| {
                    node != alias
                        || children(parameters)
                            .iter()
                            .any(|parameter| parameter.kind() != "lifetime_parameter")
                });
        if unsupported_parameters || matches!(node.kind(), "trait_item" | "impl_item") {
            return false;
        }
        let Some(parent) = node.parent() else {
            return true;
        };
        node = parent;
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

fn generic_declaration(n: Node<'_>, source: &[u8]) -> Option<codegraide_core::GenericDeclaration> {
    let list = n.child_by_field_name("type_parameters");
    let constraints = children(n)
        .iter()
        .find(|child| child.kind() == "where_clause")
        .map(|clause| text(*clause, source));
    if list.is_none() && constraints.is_none() {
        return None;
    }
    let parameters = list
        .map(children)
        .unwrap_or_default()
        .into_iter()
        .filter(|child| !matches!(child.kind(), "line_comment" | "block_comment"))
        .map(|parameter| generic_parameter(parameter, source))
        .collect::<Vec<_>>();
    let complete = !n.has_error()
        && !conditional(n, source)
        && parameters.iter().all(|parameter| {
            parameter.kind != codegraide_core::GenericParameterKind::Unknown
                && !parameter.name.is_empty()
        });
    Some(codegraide_core::GenericDeclaration {
        parameters,
        constraints,
        span: span(n),
        complete,
    })
}

fn generic_parameter(n: Node<'_>, source: &[u8]) -> codegraide_core::GenericParameter {
    use codegraide_core::GenericParameterKind;
    let field = |name| n.child_by_field_name(name).map(|node| text(node, source));
    codegraide_core::GenericParameter {
        kind: match n.kind() {
            "type_parameter" => GenericParameterKind::Type,
            "const_parameter" => GenericParameterKind::Value,
            "lifetime_parameter" => GenericParameterKind::Lifetime,
            _ => GenericParameterKind::Unknown,
        },
        name: field("name").unwrap_or_default(),
        spelling: text(n, source),
        type_spelling: field("type"),
        bounds: field("bounds"),
        default: field("default_type").or_else(|| field("value")),
        span: span(n),
    }
}

// Preserve written access without interpreting privacy or enclosing module access.
fn declaration_visibility(
    n: Node<'_>,
    source: &[u8],
) -> Option<codegraide_core::DeclarationVisibility> {
    use codegraide_core::{DeclarationVisibility, WrittenVisibility};
    if !matches!(
        n.kind(),
        "function_item"
            | "function_signature_item"
            | "mod_item"
            | "struct_item"
            | "enum_item"
            | "enum_variant"
            | "trait_item"
            | "union_item"
            | "type_item"
            | "associated_type"
            | "const_item"
            | "static_item"
            | "use_declaration"
            | "extern_crate_declaration"
            | "field_declaration"
    ) {
        return None;
    }
    let modifiers = children(n)
        .into_iter()
        .filter(|child| child.kind() == "visibility_modifier")
        .collect::<Vec<_>>();
    let visibility = match modifiers.as_slice() {
        [] => WrittenVisibility::Inherited,
        [modifier] if text(*modifier, source) == "pub" => WrittenVisibility::Public,
        [modifier] => WrittenVisibility::Restricted(text(*modifier, source)),
        _ => WrittenVisibility::Unknown,
    };
    Some(DeclarationVisibility {
        complete: !n.has_error()
            && !conditional(n, source)
            && !matches!(visibility, WrittenVisibility::Unknown),
        visibility,
        span: span(n),
    })
}

// Classify written items without changing extraction or traversal state.
fn item_kind(n: Node<'_>) -> Option<SymbolKind> {
    match n.kind() {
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
        "enum_variant" => Some(SymbolKind::EnumVariant),
        "trait_item" => Some(SymbolKind::Trait),
        "union_item" => Some(SymbolKind::Union),
        "type_item" => Some(SymbolKind::TypeAlias),
        _ => None,
    }
}
