//! Query visible symbols without retaining grammar nodes or rebuilding the index per call.
use codegraide_core::{CallReference, FileAnalysis, ProjectSymbol, SourceSpan, SymbolKind};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct VisibleSymbols<'a> {
    catalog: &'a BTreeMap<String, codegraide_core::LocalModule>,
    pub symbols: &'a [ProjectSymbol],
    pub by_name: &'a BTreeMap<String, Vec<usize>>,
    methods_by_name: BTreeMap<&'a str, Vec<usize>>,
    member_inventories:
        BTreeMap<(&'a Path, usize), Vec<&'a codegraide_core::CallableMemberInventory>>,
    scopes: ScopeIndex<'a>,
    generic_declarations: GenericIndex<'a>,
    pub implementations: crate::implementation_index::ImplementationIndex<'a>,
}
impl<'a> VisibleSymbols<'a> {
    pub fn new(
        symbols: &'a [ProjectSymbol],
        by_name: &'a BTreeMap<String, Vec<usize>>,
        files: impl IntoIterator<Item = &'a FileAnalysis>,
        catalog: &'a BTreeMap<String, codegraide_core::LocalModule>,
    ) -> Self {
        let files = files.into_iter().collect::<Vec<_>>();
        Self {
            catalog,
            symbols,
            by_name,
            methods_by_name: index_methods(symbols),
            scopes: index_scopes(files.iter().copied()),
            implementations: crate::implementation_index::ImplementationIndex::new(
                files.iter().copied(),
                catalog,
            ),
            member_inventories: index_member_inventories(&files),
            generic_declarations: index_generic_declarations(files),
        }
    }

    /// A known Cargo identity is required on both sides; unlinked files are not crates.
    pub fn distinct_compilation_units(&self, left: &ProjectSymbol, right: &ProjectSymbol) -> bool {
        matches!((self.compilation_unit(left), self.compilation_unit(right)),
            (Some(left), Some(right)) if left != right)
    }

    fn compilation_unit(&self, symbol: &ProjectSymbol) -> Option<&str> {
        let module = symbol.id.module.qualified_name();
        if self.catalog.get(module)?.path != symbol.path {
            return None;
        }
        let root = module.split("::").next()?;
        if root.starts_with("unlinked@") {
            return None;
        }
        self.catalog
            .get_key_value(root)
            .map(|(name, _)| name.as_str())
    }

    pub fn callable_members(&self, symbol: &ProjectSymbol) -> Option<&[String]> {
        let records = self
            .member_inventories
            .get(&(symbol.path.as_path(), symbol.span.start_byte))?;
        let first = *records.first()?;
        if first.span != symbol.span || records.iter().any(|record| *record != first) {
            return None;
        }
        first.names.as_deref()
    }

    /// Name candidates only; callers still check implementation and visibility.
    pub fn method_indices(&self, name: &str) -> &[usize] {
        self.methods_by_name
            .get(name.strip_prefix("r#").unwrap_or(name))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Complete exact-span declaration evidence is required for new trait dispatch claims.
    pub fn declaration_complete(&self, symbol: &ProjectSymbol) -> bool {
        self.scope(symbol)
            .is_some_and(|scope| scope.declaration_complete == Some(true))
    }

    /// A definition and its containing declarations must not require attribute expansion.
    pub fn unattributed_definition(&self, symbol: &ProjectSymbol) -> bool {
        self.scope(symbol)
            .is_some_and(|scope| scope.unattributed_definition == Some(true))
    }

    /// Exclusion needs stable declaration evidence, not just a written false bound.
    pub fn exclusion_evidence(&self, symbol: &ProjectSymbol) -> bool {
        self.declaration_complete(symbol)
            && self.scope_known(symbol)
            && self
                .scope(symbol)
                .is_some_and(|scope| scope.untransformed_definition == Some(true))
    }

    /// A reported target must retain its declaration and implementation identity.
    pub fn target_identity_stable(&self, symbol: &ProjectSymbol) -> bool {
        self.declaration_complete(symbol)
            && self.scope_known(symbol)
            && self
                .scope(symbol)
                .is_some_and(|scope| scope.preserved_definition == Some(true))
            && self
                .implementation(symbol)
                .is_none_or(|implementation| implementation.header_stable == Some(true))
    }

    pub fn implementation(
        &self,
        symbol: &ProjectSymbol,
    ) -> Option<&codegraide_core::TypeImplementation> {
        self.scope(symbol)?.implementation.get()
    }

    pub fn generic_declaration(
        &self,
        symbol: &ProjectSymbol,
    ) -> Option<&codegraide_core::GenericDeclaration> {
        self.generic_declarations
            .get(symbol.path.as_path())?
            .get(&symbol.span.start_byte)?
            .as_ref()
            .copied()
            .filter(|declaration| declaration.span == symbol.span && declaration.complete)
    }

    /// Generic names can shadow prelude types even though they are not symbols.
    pub fn type_parameter_may_shadow(&self, symbol: &ProjectSymbol, name: &str) -> bool {
        if !self.scope_known(symbol)
            || (symbol
                .signature
                .as_ref()
                .is_some_and(|signature| signature.template_parameter_count > 0)
                && self.generic_declaration(symbol).is_none())
        {
            return true;
        }
        let declared = self
            .generic_declarations
            .get(symbol.path.as_path())
            .is_some_and(|declarations| {
                declarations
                    .range(..=symbol.span.start_byte)
                    .any(|(_, evidence)| match evidence {
                        None => true,
                        Some(declaration) => {
                            contains(declaration.span, symbol.span)
                                && (!declaration.complete
                                    || declaration.parameters.iter().any(|parameter| {
                                        parameter.kind
                                            == codegraide_core::GenericParameterKind::Type
                                            && parameter
                                                .name
                                                .strip_prefix("r#")
                                                .unwrap_or(&parameter.name)
                                                == name
                                    }))
                        }
                    })
            });
        declared
            || self.implementation(symbol).is_some_and(|implementation| {
                !implementation.complete
                    || implementation.parameters.iter().any(|parameter| {
                        let name_part = parameter
                            .split([':', '='])
                            .next()
                            .unwrap_or_default()
                            .trim();
                        name_part.strip_prefix("r#").unwrap_or(name_part) == name
                    })
            })
    }

    pub fn same_implementation(&self, source: &ProjectSymbol, target: &ProjectSymbol) -> bool {
        source.path == target.path
            && source.id.module == target.id.module
            && self.implementation(source).is_some_and(|implementation| {
                implementation.complete
                    && implementation.interface.is_none()
                    && self
                        .implementation(target)
                        .is_some_and(|other| other.span == implementation.span)
            })
    }

    pub fn scope_known(&self, symbol: &ProjectSymbol) -> bool {
        !self.scope(symbol).is_some_and(|scope| {
            scope.uncertain
                || matches!(scope.region, RegionEvidence::Conflicting)
                || matches!(scope.implementation, ImplementationEvidence::Conflicting)
        })
    }

    pub fn indices(&self, name: &str, source: &ProjectSymbol, call: &CallReference) -> Vec<usize> {
        let mut nearest = usize::MAX;
        let mut found = Vec::new();
        let mut uncertain = Vec::new();
        for &index in self.by_name.get(name).into_iter().flatten() {
            let target = &self.symbols[index];
            if self
                .scope(target)
                .is_some_and(|scope| matches!(scope.region, RegionEvidence::Conflicting))
            {
                uncertain.push(index);
                continue;
            }
            let rank = if let Some(region) = self.scope(target).and_then(|scope| scope.region.get())
            {
                if source.path != target.path
                    || source.id.module != target.id.module
                    || !contains(region, call.span)
                {
                    continue;
                }
                region.end_byte - region.start_byte
            } else {
                usize::MAX
            };
            if rank < nearest {
                nearest = rank;
                found.clear();
            }
            if rank == nearest {
                found.push(index);
            }
        }
        found.extend(uncertain);
        found
    }

    pub fn scope_width(
        &self,
        name: &str,
        source: &ProjectSymbol,
        call: &CallReference,
    ) -> Result<Option<usize>, &'static str> {
        let indices = self.indices(name, source, call);
        if indices
            .iter()
            .any(|&index| !self.scope_known(&self.symbols[index]))
        {
            return Err(
                "Local item precedence is unknown because scope evidence is missing or conflicting",
            );
        }
        let Some(&index) = indices.first() else {
            return Ok(None);
        };
        let symbol = &self.symbols[index];
        Ok(Some(
            self.scope(symbol)
                .and_then(|scope| scope.region.get())
                .map_or(usize::MAX, |region| region.end_byte - region.start_byte),
        ))
    }

    fn scope(&self, symbol: &ProjectSymbol) -> Option<&SymbolScope<'a>> {
        self.scopes
            .get(symbol.path.as_path())?
            .get(&symbol.span.start_byte)
    }

    pub fn contains(&self, name: &str, source: &ProjectSymbol, call: &CallReference) -> bool {
        !self.indices(name, source, call).is_empty()
    }
}
// Borrow file paths once and keep each source location's evidence together.
type ScopeIndex<'a> = BTreeMap<&'a Path, BTreeMap<usize, SymbolScope<'a>>>;

#[derive(Default)]
struct SymbolScope<'a> {
    declaration_complete: Option<bool>,
    unattributed_definition: Option<bool>,
    untransformed_definition: Option<bool>,
    preserved_definition: Option<bool>,
    region: RegionEvidence,
    uncertain: bool,
    implementation: ImplementationEvidence<'a>,
}

impl<'a> SymbolScope<'a> {
    fn read(
        file: &'a FileAnalysis,
        span: SourceSpan,
        parent: Option<&codegraide_core::SymbolId>,
    ) -> Self {
        let region = RegionEvidence::read(file, span);
        let declarations = || {
            file.facts
                .declaration_visibility
                .iter()
                .filter(|d| d.span == span)
        };
        let declaration_complete = declarations()
            .next()
            .is_some_and(|first| first.complete && declarations().all(|other| other == first));
        let unattributed_definition = attribute_evidence(file, span, |_| false);
        let untransformed_definition = attribute_evidence(file, span, |attribute| {
            crate::attributes::is_lint(&attribute.expression)
        });
        let preserved_definition = attribute_evidence(file, span, |attribute| {
            crate::attributes::preserves_definition(&attribute.expression)
        });
        Self {
            declaration_complete: Some(declaration_complete),
            unattributed_definition,
            untransformed_definition,
            preserved_definition,
            uncertain: region.get().is_none() && needs_local_region(file, parent),
            region,
            implementation: ImplementationEvidence::read(file, span),
        }
    }

    fn has_evidence(&self) -> bool {
        self.declaration_complete.is_some()
            || self.unattributed_definition.is_some()
            || self.untransformed_definition.is_some()
            || self.preserved_definition.is_some()
            || !matches!(self.region, RegionEvidence::Absent)
            || self.uncertain
            || !matches!(self.implementation, ImplementationEvidence::Absent)
    }

    // Absent later evidence cannot erase earlier facts; region and implementation
    // conflicts survive repeated symbol and declaration locations.
    fn merge(&mut self, other: Self) {
        if let Some(complete) = other.declaration_complete {
            self.declaration_complete = Some(self.declaration_complete.unwrap_or(true) && complete);
        }
        if let Some(unattributed) = other.unattributed_definition {
            self.unattributed_definition =
                Some(self.unattributed_definition.unwrap_or(true) && unattributed);
        }
        if let Some(stable) = other.untransformed_definition {
            self.untransformed_definition =
                Some(self.untransformed_definition.unwrap_or(true) && stable);
        }

        if let Some(preserved) = other.preserved_definition {
            self.preserved_definition =
                Some(self.preserved_definition.unwrap_or(true) && preserved);
        }
        self.region.merge(other.region);
        self.implementation.merge(other.implementation);
        self.uncertain |= other.uncertain;
    }
}

#[derive(Default)]
enum RegionEvidence {
    #[default]
    Absent,
    Known(SourceSpan),
    Conflicting,
}
impl RegionEvidence {
    fn read(file: &FileAnalysis, span: SourceSpan) -> Self {
        let enclosing = || {
            file.facts
                .lexical_scopes
                .iter()
                .filter(|scope| contains(**scope, span))
        };
        let width = |scope: &SourceSpan| scope.end_byte - scope.start_byte;
        let Some(nearest) = enclosing().min_by_key(|scope| width(scope)) else {
            return Self::Absent;
        };
        if enclosing().any(|other| width(other) == width(nearest) && other != nearest) {
            Self::Conflicting
        } else {
            Self::Known(*nearest)
        }
    }
    fn get(&self) -> Option<SourceSpan> {
        match self {
            Self::Known(span) => Some(*span),
            Self::Absent | Self::Conflicting => None,
        }
    }
    fn merge(&mut self, other: Self) {
        match (&*self, &other) {
            (_, Self::Absent) | (Self::Conflicting, _) => {}
            (Self::Absent, _) => *self = other,
            (Self::Known(left), Self::Known(right)) if left == right => {}
            _ => *self = Self::Conflicting,
        }
    }
}

// Missing evidence is neutral, repeated evidence is idempotent, and conflicts
// remain conflicts regardless of insertion order.
#[derive(Default)]
enum ImplementationEvidence<'a> {
    #[default]
    Absent,
    Known(&'a codegraide_core::TypeImplementation),
    Conflicting,
}

impl<'a> ImplementationEvidence<'a> {
    fn read(file: &'a FileAnalysis, span: SourceSpan) -> Self {
        let enclosing = || {
            file.facts
                .type_implementations
                .iter()
                .filter(|implementation| contains(implementation.span, span))
        };
        let width = |implementation: &codegraide_core::TypeImplementation| {
            implementation.span.end_byte - implementation.span.start_byte
        };
        let Some(nearest) = enclosing().min_by_key(|implementation| width(implementation)) else {
            return Self::Absent;
        };
        if enclosing().any(|other| width(other) == width(nearest) && other != nearest) {
            Self::Conflicting
        } else {
            Self::Known(nearest)
        }
    }

    fn get(&self) -> Option<&'a codegraide_core::TypeImplementation> {
        match self {
            Self::Known(implementation) => Some(implementation),
            Self::Absent | Self::Conflicting => None,
        }
    }

    fn merge(&mut self, other: Self) {
        match (&*self, &other) {
            (_, Self::Absent) | (Self::Conflicting, _) => {}
            (Self::Absent, _) => *self = other,
            (Self::Known(left), Self::Known(right)) if left == right => {}
            _ => *self = Self::Conflicting,
        }
    }
}

fn index_scopes<'a>(files: impl IntoIterator<Item = &'a FileAnalysis>) -> ScopeIndex<'a> {
    let mut scopes = ScopeIndex::new();
    for file in files {
        for (span, parent) in file
            .facts
            .symbols
            .iter()
            .map(|symbol| (symbol.span, symbol.parent_id.as_ref()))
            .chain(
                file.facts
                    .declarations
                    .iter()
                    .map(|symbol| (symbol.span, symbol.parent_id.as_ref())),
            )
        {
            let evidence = SymbolScope::read(file, span, parent);
            if evidence.has_evidence() {
                scopes
                    .entry(file.path.as_path())
                    .or_default()
                    .entry(span.start_byte)
                    .or_default()
                    .merge(evidence);
            }
        }
    }
    scopes
}

fn index_member_inventories<'a>(
    files: &[&'a FileAnalysis],
) -> BTreeMap<(&'a Path, usize), Vec<&'a codegraide_core::CallableMemberInventory>> {
    let mut index: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for file in files {
        for inventory in &file.facts.callable_member_inventories {
            index
                .entry((file.path.as_path(), inventory.span.start_byte))
                .or_default()
                .push(inventory);
        }
    }
    index
}

// A present None records disagreement and must not be replaced by later facts.
type GenericIndex<'a> =
    BTreeMap<&'a Path, BTreeMap<usize, Option<&'a codegraide_core::GenericDeclaration>>>;

fn index_generic_declarations<'a>(
    files: impl IntoIterator<Item = &'a FileAnalysis>,
) -> GenericIndex<'a> {
    let mut index = GenericIndex::new();
    for file in files {
        for declaration in &file.facts.generic_declarations {
            let evidence = index
                .entry(file.path.as_path())
                .or_default()
                .entry(declaration.span.start_byte)
                .or_insert(Some(declaration));
            if *evidence != Some(declaration) {
                *evidence = None;
            }
        }
    }
    index
}

fn index_methods(symbols: &[ProjectSymbol]) -> BTreeMap<&str, Vec<usize>> {
    let mut methods: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, symbol) in symbols.iter().enumerate() {
        if symbol.id.kind == SymbolKind::Method {
            if let Some((_, name)) = symbol.id.qualified_name.rsplit_once("::") {
                methods
                    .entry(name.strip_prefix("r#").unwrap_or(name))
                    .or_default()
                    .push(index);
            }
        }
    }
    methods
}

pub(crate) fn contains(outer: SourceSpan, inner: SourceSpan) -> bool {
    outer.start_byte <= inner.start_byte && inner.end_byte <= outer.end_byte
}

pub(crate) fn enclosing_region(file: &FileAnalysis, span: SourceSpan) -> Option<SourceSpan> {
    RegionEvidence::read(file, span).get()
}

// A callable ancestor requires local visibility evidence. Missing/cyclic parent
// chains cannot prove module ownership either. Bounded traversal accepts owned
// facts from callers without assuming a well-formed parser tree.
fn needs_local_region<'a>(
    file: &'a FileAnalysis,
    mut parent: Option<&'a codegraide_core::SymbolId>,
) -> bool {
    for _ in 0..=file.facts.symbols.len() {
        let Some(id) = parent else {
            return false;
        };
        let Some(owner) = file.facts.symbols.iter().find(|symbol| &symbol.id == id) else {
            return true;
        };
        if owner.kind.is_callable() {
            return true;
        }
        parent = owner.parent_id.as_ref();
    }
    true
}

fn attribute_evidence(
    file: &FileAnalysis,
    span: SourceSpan,
    accepts: impl Fn(&codegraide_core::Decorator) -> bool,
) -> Option<bool> {
    file.facts
        .symbols
        .iter()
        .find(|symbol| symbol.span == span)
        .map(|_| {
            file.facts
                .file_attributes
                .iter()
                .chain(
                    file.facts
                        .symbols
                        .iter()
                        .filter(|symbol| contains(symbol.span, span))
                        .flat_map(|symbol| &symbol.decorators),
                )
                .all(accepts)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn region_merges_keep_conflicts_and_identical_repeats() {
        let file = codegraide_core::LanguageAnalyzer::analyze(
            &mut crate::RustAnalyzer::new().unwrap(),
            codegraide_core::AnalysisInput {
                path: Path::new("lib.rs"),
                source: b"fn run() { {} }",
            },
        );
        let spans = &file.facts.lexical_scopes;
        assert_eq!(spans.len(), 2);
        for reverse in [false, true] {
            let (first, second) = if reverse {
                (spans[1], spans[0])
            } else {
                (spans[0], spans[1])
            };
            let mut scope = SymbolScope::default();
            for span in [first, first] {
                scope.merge(SymbolScope {
                    region: RegionEvidence::Known(span),
                    ..Default::default()
                });
            }
            assert_eq!(scope.region.get(), Some(first));
            scope.merge(SymbolScope {
                region: RegionEvidence::Known(second),
                ..Default::default()
            });
            scope.merge(SymbolScope::default());
            scope.merge(SymbolScope {
                region: RegionEvidence::Known(first),
                ..Default::default()
            });
            assert!(matches!(scope.region, RegionEvidence::Conflicting));
            assert!(scope.has_evidence());
        }
    }
    #[test]
    fn attribute_uncertainty_survives_reordered_and_absent_evidence() {
        for values in [[true, false], [false, true]] {
            let mut scope = SymbolScope::default();
            assert_eq!(scope.unattributed_definition, None);
            assert_eq!(scope.untransformed_definition, None);
            assert_eq!(scope.preserved_definition, None);
            for value in values {
                scope.merge(SymbolScope {
                    unattributed_definition: Some(value),
                    untransformed_definition: Some(value),
                    preserved_definition: Some(value),
                    ..Default::default()
                });
                scope.merge(SymbolScope::default());
            }
            scope.merge(SymbolScope {
                unattributed_definition: Some(true),
                untransformed_definition: Some(true),
                preserved_definition: Some(true),
                ..Default::default()
            });
            assert_eq!(scope.unattributed_definition, Some(false));
            assert_eq!(scope.untransformed_definition, Some(false));
            assert_eq!(scope.preserved_definition, Some(false));
            assert!(scope.has_evidence());
        }
    }
}
