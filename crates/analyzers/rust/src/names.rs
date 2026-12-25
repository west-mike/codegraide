//! Written-name lookup and expansion, independent of receiver/method selection.
use crate::imports::ImportIndex;
use crate::local_imports::LocalImports;
use crate::namespaces::LookupNamespace;
use crate::paths::{expand_path, qualify};
use crate::prelude::PreludeIndex;
use crate::scopes::VisibleSymbols;
use codegraide_core::{CallForm, CallReference, ProjectSymbol, SymbolKind};

pub(crate) enum LookupPath {
    Written(String),
    Namespace(String),
    PreludeType(String),
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    module: &'a str,
    lexical: &'a str,
}

pub(crate) struct LookupPaths {
    pub paths: Vec<LookupPath>,
    pub inferred: bool,
}

pub(crate) fn paths(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    visible: &VisibleSymbols<'_>,
    bindings: &ImportIndex,
) -> Result<LookupPaths, &'static str> {
    paths_in(
        call,
        source,
        Scope {
            module: context,
            lexical: lexical_scope(source, context),
        },
        visible,
        bindings,
        path_namespace(call),
    )
}

fn paths_in(
    call: &CallReference,
    source: &ProjectSymbol,
    scope: Scope<'_>,
    visible: &VisibleSymbols<'_>,
    bindings: &ImportIndex,
    namespace: LookupNamespace,
) -> Result<LookupPaths, &'static str> {
    let context = scope.module;
    let mut paths = Vec::new();
    let inferred = false;
    if call.callee.starts_with("crate::")
        || call.callee.starts_with("self::")
        || call.callee.starts_with("super::")
        || call.callee.starts_with("::")
    {
        paths.push(if call.callee.starts_with("::") {
            LookupPath::Namespace(call.callee.clone())
        } else {
            LookupPath::Written(expand_path(&call.callee, context))
        });
    } else {
        // Search each enclosing item scope before the module, stopping there:
        // outer modules are not implicit lexical imports in Rust.
        let mut scope = scope.lexical;
        loop {
            let head = call.callee.split("::").next().unwrap_or_default();
            let binding = qualify(scope, head);
            match binding_in(&binding, namespace, visible, bindings, source, call) {
                ScopeBinding::ValueOnly => {}
                ScopeBinding::Absent => {
                    paths.push(LookupPath::Written(qualify(scope, &call.callee)))
                }
                ScopeBinding::Possible => {
                    paths.push(LookupPath::Written(qualify(scope, &call.callee)));
                    return Ok(LookupPaths { paths, inferred });
                }
            }
            if scope == context {
                break;
            }
            match scope.rsplit_once("::") {
                Some((parent, _)) if parent.starts_with(context) => scope = parent,
                _ => break,
            }
        }
        let head = call.callee.split("::").next().unwrap_or_default();
        if (call.receiver_type_hint.as_deref() == Some(head) || call.form == CallForm::Qualified)
            && !visible.type_parameter_may_shadow(source, head)
        {
            paths.push(LookupPath::PreludeType(call.callee.clone()));
        }
        paths.push(LookupPath::Namespace(call.callee.clone()));
    }
    if namespace == LookupNamespace::Any
        && call.form == CallForm::Free
        && source.signature.as_ref().is_some_and(|s| {
            s.parameters
                .iter()
                .any(|p| p.name.as_deref() == Some(&call.callee))
        })
    {
        return Err("Call through a parameter; runtime target is unknown");
    }
    Ok(LookupPaths { paths, inferred })
}

pub(crate) fn expand(
    paths: Vec<LookupPath>,
    context: &str,
    bindings: &ImportIndex,
    prelude: &PreludeIndex,
) -> Vec<crate::imports::ExpandedPaths> {
    paths
        .into_iter()
        .map(|path| match path {
            LookupPath::Written(path) => bindings.expand(&path),
            LookupPath::PreludeType(path) => {
                if bindings.has_wildcard(context) {
                    crate::imports::ExpandedPaths::default()
                } else {
                    prelude
                        .type_path(context, &path)
                        .map_or_else(crate::imports::ExpandedPaths::default, |path| {
                            bindings.expand(&path)
                        })
                }
            }
            LookupPath::Namespace(path) => bindings.expand_namespace(
                context,
                &path,
                prelude.implicit_names_enabled(context),
                prelude.standard_namespace_available(context, &path),
            ),
        })
        .collect()
}

/// Alias declarations introduce a name, not a namespace for their targets.
pub(crate) fn lexical_scope<'a>(source: &'a ProjectSymbol, context: &'a str) -> &'a str {
    if source.id.kind == SymbolKind::TypeAlias {
        source
            .id
            .qualified_name
            .rsplit_once("::")
            .map_or(context, |(parent, _)| parent)
    } else {
        &source.id.qualified_name
    }
}

/// A non-callable item or incomplete alias still shadows a prelude type.
pub(crate) fn lexical_name_exists(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    head: &str,
    visible: &VisibleSymbols<'_>,
    bindings: &ImportIndex,
) -> bool {
    lexical_name_exists_in(
        call,
        source,
        context,
        head,
        visible,
        bindings,
        LookupNamespace::Any,
    )
}

fn lexical_name_exists_in(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    head: &str,
    visible: &VisibleSymbols<'_>,
    bindings: &ImportIndex,
    namespace: LookupNamespace,
) -> bool {
    let mut scope = lexical_scope(source, context);
    loop {
        let name = qualify(scope, head);
        if matches!(
            binding_in(&name, namespace, visible, bindings, source, call),
            ScopeBinding::Possible
        ) {
            return true;
        }
        if scope == context {
            return false;
        }
        match scope.rsplit_once("::") {
            Some((parent, _)) if parent.starts_with(context) => scope = parent,
            _ => return false,
        }
    }
}

pub(crate) fn local_import_paths(
    call: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    visible: &VisibleSymbols<'_>,
    imports: &LocalImports,
    bindings: &ImportIndex,
) -> Result<Option<crate::imports::ExpandedPaths>, &'static str> {
    checked_local_import(
        call,
        source,
        Scope {
            module: context,
            lexical: lexical_scope(source, context),
        },
        visible,
        filtered_local_import(
            call,
            source,
            context,
            imports,
            bindings,
            visible,
            path_namespace(call),
        ),
        path_namespace(call),
    )
}

fn checked_local_import(
    call: &CallReference,
    source: &ProjectSymbol,
    scope: Scope<'_>,
    visible: &VisibleSymbols<'_>,
    local: Option<crate::local_imports::LocalExpansion>,
    namespace: LookupNamespace,
) -> Result<Option<crate::imports::ExpandedPaths>, &'static str> {
    let context = scope.module;
    let Some(local) = local else {
        return Ok(None);
    };
    if !local.scope_known {
        return Err("Local import visibility is unknown because lexical scope evidence is missing");
    }
    let head = call.callee.split("::").next().unwrap_or_default();
    let mut scope = scope.lexical;
    loop {
        let candidate = qualify(scope, head);
        let width = if namespace == LookupNamespace::Type
            && only_values(std::iter::once(candidate.as_str()), visible, source, call)
        {
            None
        } else {
            visible.scope_width(&candidate, source, call)?
        };
        if let Some(width) = width {
            if width < local.width || (width == local.width && local.wildcard) {
                return Ok(None);
            }
            if width == local.width {
                return Err("Competing local item and named import require compiler visibility");
            }
            break;
        }
        if scope == context {
            break;
        }
        match scope.rsplit_once("::") {
            Some((parent, _)) if parent.starts_with(context) => scope = parent,
            _ => break,
        }
    }
    Ok(Some(local.paths))
}

#[derive(Clone, Copy)]
pub(crate) struct Lookup<'a> {
    pub visible: &'a VisibleSymbols<'a>,
    pub bindings: &'a ImportIndex,
    pub prelude: &'a PreludeIndex,
    pub local_imports: &'a LocalImports,
}

impl Lookup<'_> {
    pub fn expand_type(
        &self,
        query: &CallReference,
        source: &ProjectSymbol,
    ) -> Option<Vec<crate::imports::ExpandedPaths>> {
        let context = source.language_module.as_deref()?;
        self.expand_type_from(query, source, lexical_scope(source, context))
    }

    /// Resolve a declaration header from its enclosing scope, not its member body.
    pub fn expand_type_from(
        &self,
        query: &CallReference,
        source: &ProjectSymbol,
        lexical: &str,
    ) -> Option<Vec<crate::imports::ExpandedPaths>> {
        let module = source.language_module.as_deref()?;
        self.expand_in(
            query,
            source,
            Scope { module, lexical },
            LookupNamespace::Type,
        )
    }

    fn expand_in(
        &self,
        query: &CallReference,
        source: &ProjectSymbol,
        scope: Scope<'_>,
        namespace: LookupNamespace,
    ) -> Option<Vec<crate::imports::ExpandedPaths>> {
        let context = scope.module;
        let paths = paths_in(query, source, scope, self.visible, self.bindings, namespace)
            .ok()?
            .paths;
        let local = self.local_import_in(query, source, context, namespace);
        match checked_local_import(query, source, scope, self.visible, local, namespace).ok()? {
            Some(local) => Some(vec![self.bindings.expand_candidates(local)]),
            None => Some(expand(paths, context, self.bindings, self.prelude)),
        }
    }
    /// Unknown bindings remain possible type shadows; only proven values are skipped.
    pub fn type_name_may_exist(&self, query: &CallReference, source: &ProjectSymbol) -> bool {
        let Some(context) = source.language_module.as_deref() else {
            return true;
        };
        lexical_name_exists_in(
            query,
            source,
            context,
            &query.callee,
            self.visible,
            self.bindings,
            LookupNamespace::Type,
        ) || self
            .local_import_in(query, source, context, LookupNamespace::Type)
            .is_some()
    }

    fn local_import_in(
        &self,
        query: &CallReference,
        source: &ProjectSymbol,
        context: &str,
        namespace: LookupNamespace,
    ) -> Option<crate::local_imports::LocalExpansion> {
        filtered_local_import(
            query,
            source,
            context,
            self.local_imports,
            self.bindings,
            self.visible,
            namespace,
        )
    }
    pub fn matches_standard_type(
        &self,
        name: &str,
        canonical_paths: &[&str],
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> bool {
        let Some(context) = source.language_module.as_deref() else {
            return false;
        };
        if !name.starts_with("::") && self.bindings.has_wildcard(context) {
            return false;
        }
        let query = query(name, call);
        let Some(expanded) = self.expand_type(&query, source) else {
            return false;
        };
        for paths in expanded {
            if paths.incomplete || paths.unchecked || paths.targets.len() > 1 {
                return false;
            }
            for path in paths.targets {
                if !self.visible.indices(&path, source, &query).is_empty() {
                    return false;
                }
                if canonical_paths.contains(&path.as_str()) {
                    return true;
                }
            }
        }
        false
    }
}

pub(crate) fn query(name: &str, call: &CallReference) -> CallReference {
    let mut query = call.clone();
    query.callee = name.to_owned();
    query.components = name.split("::").map(str::to_owned).collect();
    query.form = CallForm::Free;
    query.receiver = None;
    query.receiver_type_hint = None;
    query.receiver_type_span = None;
    query
}

fn expanded_values(
    paths: &crate::imports::ExpandedPaths,
    visible: &VisibleSymbols<'_>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> bool {
    !paths.incomplete
        && !paths.unchecked
        && only_values(
            paths.targets.iter().map(String::as_str),
            visible,
            source,
            call,
        )
}

fn only_values<'a>(
    paths: impl IntoIterator<Item = &'a str>,
    visible: &VisibleSymbols<'_>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> bool {
    let mut paths = paths.into_iter().peekable();
    paths.peek().is_some()
        && paths.all(|path| {
            let indices = visible.indices(path, source, call);
            !indices.is_empty()
                && indices.iter().all(|&index| {
                    let item = &visible.symbols[index];
                    !crate::namespaces::may_occupy_type_namespace(item.id.kind)
                        && visible.scope_known(item)
                        && visible.declaration_complete(item)
                        && visible.unattributed_definition(item)
                })
        })
}

enum ScopeBinding {
    Absent,
    ValueOnly,
    Possible,
}

fn binding_in(
    binding: &str,
    namespace: LookupNamespace,
    visible: &VisibleSymbols<'_>,
    bindings: &ImportIndex,
    source: &ProjectSymbol,
    call: &CallReference,
) -> ScopeBinding {
    let local = visible.contains(binding, source, call);
    let imported = bindings.contains_binding(binding);
    if !local && !imported {
        return ScopeBinding::Absent;
    }
    if namespace == LookupNamespace::Any
        || (local && !only_values(std::iter::once(binding), visible, source, call))
        || (imported && !expanded_values(&bindings.expand(binding), visible, source, call))
    {
        ScopeBinding::Possible
    } else {
        ScopeBinding::ValueOnly
    }
}

// A qualified path's leading component names a type or module, never a callable value.
fn path_namespace(call: &CallReference) -> LookupNamespace {
    if call.form == CallForm::Qualified && call.callee.contains("::") {
        LookupNamespace::Type
    } else {
        LookupNamespace::Any
    }
}

fn filtered_local_import(
    query: &CallReference,
    source: &ProjectSymbol,
    context: &str,
    imports: &LocalImports,
    bindings: &ImportIndex,
    visible: &VisibleSymbols<'_>,
    namespace: LookupNamespace,
) -> Option<crate::local_imports::LocalExpansion> {
    imports.lookup_filtered(query, source, context, |paths| {
        namespace == LookupNamespace::Any
            || !expanded_values(
                &bindings.expand_candidates(paths.clone()),
                visible,
                source,
                query,
            )
    })
}
