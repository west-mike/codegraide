//! Associated calls after ordinary written target lookup fails.
use crate::implementation_patterns::Application;
use crate::imports::ExpandedPaths;
use crate::method_candidates::Search;
use crate::trait_visibility::TraitVisibility;
use codegraide_core::{CallForm, CallReference, ProjectSymbol, SymbolKind};

pub(crate) fn candidates(
    call: &CallReference,
    source: &ProjectSymbol,
    expanded: &[ExpandedPaths],
    traits: &TraitVisibility<'_>,
) -> Option<Result<Vec<usize>, &'static str>> {
    if call.form != CallForm::Qualified
        || call.receiver_type_hint.is_some()
        || call.callee.starts_with("Self::")
    {
        return None;
    }
    let nominal = match find_nominal(expanded, source, call, traits.visible) {
        Ok(Some(nominal)) => nominal,
        Ok(None) => return None,
        Err(reason) => return Some(Err(reason)),
    };
    let search = Search {
        ty: (&traits.visible.symbols[nominal.index]).into(),
        source,
        call,
        names: traits.names(),
        application: Application::Arguments(&[]),
        traits: Some(traits),
    };
    // Implementations can be declared outside the nominal type's module.
    // Preserve lexical symbol identity while selecting through implementation evidence.
    match search.inherent(nominal.method) {
        Err(reason) => return Some(Err(reason)),
        Ok(inherent) if !inherent.is_empty() => {
            return Some(select_inherent(inherent, traits));
        }
        Ok(_) => {}
    }
    Some(select(&search, nominal.method, traits, source, call))
}

/// Inherent methods precede traits at each supported receiver step.
pub(crate) fn receiver_candidates(
    call: &CallReference,
    source: &ProjectSymbol,
    expanded: &[ExpandedPaths],
    traits: &TraitVisibility<'_>,
    receiver: &crate::receivers::ReceiverSteps,
    application: Application<'_>,
    trait_origin: (&ProjectSymbol, &CallReference),
) -> Option<Result<Vec<usize>, &'static str>> {
    let nominal = match find_nominal(expanded, source, call, traits.visible) {
        Ok(Some(nominal)) => nominal,
        Ok(None) => return None,
        Err(reason) => return Some(Err(reason)),
    };
    let search = Search {
        ty: (&traits.visible.symbols[nominal.index]).into(),
        source,
        call,
        names: traits.names(),
        application,
        traits: Some(traits),
    };
    let candidates = match search.inherent(nominal.method) {
        Ok(candidates) if candidates.is_empty() && !receiver.is_owned() => return None,
        Ok(candidates) => candidates,
        Err(reason) => return Some(Err(reason)),
    };
    for &index in &candidates {
        let target = &traits.visible.symbols[index];
        if !traits.visible.declaration_complete(target)
            || !traits.visible.scope_known(target)
            || !crate::receivers::receiver_known(target)
        {
            return Some(Err(
                "Inherent method needs complete declaration and initial borrowed receiver evidence",
            ));
        }
    }
    if candidates
        .iter()
        .any(|&index| receiver.rank(&traits.visible.symbols[index]) == Some(0))
    {
        return Some(Ok(candidates));
    }
    if !receiver.is_owned() {
        return Some(Err(
            "Inherent method needs complete declaration and initial borrowed receiver evidence",
        ));
    }
    Some(select_receiver_step(
        &search,
        nominal.method,
        receiver,
        candidates,
        traits,
        trait_origin,
    ))
}

fn select_receiver_step(
    search: &Search<'_>,
    method: &str,
    receiver: &crate::receivers::ReceiverSteps,
    inherent: Vec<usize>,
    traits: &TraitVisibility<'_>,
    origin: (&ProjectSymbol, &CallReference),
) -> Result<Vec<usize>, &'static str> {
    let mut ranked = Vec::new();
    for index in inherent {
        if let Some(rank) = receiver.rank(&traits.visible.symbols[index]) {
            ranked.push((rank, false, index));
        }
    }
    let mut overridden = Vec::new();
    for index in search.interfaces(method)? {
        let target = &traits.visible.symbols[index];
        if !traits.visible.declaration_complete(target)
            || !traits.visible.scope_known(target)
            || !crate::receivers::receiver_known(target)
        {
            return Err("Receiver precedence needs complete trait method evidence");
        }
        let interface = traits
            .implemented_trait(target, origin.1)
            .ok_or("Receiver precedence needs checked trait identity")?;
        if traits.available(interface, origin.0, origin.1) {
            if let Some(rank) = receiver.rank(target) {
                ranked.push((rank, true, index));
                overridden.push(interface);
            }
        }
    }
    let defaults = crate::trait_defaults::candidates(
        search,
        method,
        receiver,
        ranked
            .iter()
            .filter(|&&(_, interface, _)| !interface)
            .map(|&(rank, _, _)| rank)
            .min(),
        traits,
        origin,
        &overridden,
    )?;
    ranked.extend(
        defaults
            .into_iter()
            .map(|candidate| (candidate.receiver_rank, true, candidate.symbol_index)),
    );
    ranked.sort_unstable();
    let Some(&(rank, interface, _)) = ranked.first() else {
        return Ok(Vec::new());
    };
    Ok(ranked
        .into_iter()
        .filter(|&(r, t, _)| r == rank && t == interface)
        .map(|(_, _, index)| index)
        .collect())
}

fn select_inherent(
    candidates: Vec<usize>,
    traits: &TraitVisibility<'_>,
) -> Result<Vec<usize>, &'static str> {
    for &index in &candidates {
        let target = &traits.visible.symbols[index];
        if !traits.visible.declaration_complete(target)
            || !traits.visible.scope_known(target)
            || !crate::receivers::receiver_known(target)
        {
            return Err("Inherent method declaration or receiver evidence is unavailable");
        }
        if !crate::receivers::is_static(target) {
            return Err("Associated inherent method requires explicit receiver evidence");
        }
    }
    Ok(candidates)
}

struct NominalMethod<'a> {
    index: usize,
    method: &'a str,
}

// A proven miss permits the next lexical scope; uncertainty does not.
fn find_nominal<'a>(
    expanded: &'a [ExpandedPaths],
    source: &ProjectSymbol,
    call: &CallReference,
    visible: &crate::scopes::VisibleSymbols<'_>,
) -> Result<Option<NominalMethod<'a>>, &'static str> {
    for paths in expanded {
        if let Some(nominal) = nominal_path(paths, source, call, visible)? {
            return Ok(Some(nominal));
        }
    }
    Ok(None)
}

fn nominal_path<'a>(
    paths: &'a ExpandedPaths,
    source: &ProjectSymbol,
    call: &CallReference,
    visible: &crate::scopes::VisibleSymbols<'_>,
) -> Result<Option<NominalMethod<'a>>, &'static str> {
    if paths.incomplete || paths.unchecked || paths.targets.len() > 1 {
        return Err("Associated type path evidence is incomplete, unchecked or competing");
    }
    let Some(path) = paths.targets.first() else {
        return Ok(None);
    };
    let (prefix, method) = path
        .rsplit_once("::")
        .ok_or("Associated target has no qualified type path")?;
    let types = visible.indices(prefix, source, call);
    if types.is_empty() {
        return Ok(None);
    }
    let [index] = types.as_slice() else {
        return Err("Associated type identity is ambiguous");
    };
    let ty = &visible.symbols[*index];
    if !matches!(
        ty.id.kind,
        SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Union
    ) || !visible.scope_known(ty)
        || !visible.declaration_complete(ty)
    {
        return Err("Associated type identity or declaration evidence is unavailable");
    }
    Ok(Some(NominalMethod {
        index: *index,
        method,
    }))
}

fn select(
    search: &Search<'_>,
    method: &str,
    traits: &TraitVisibility<'_>,
    source: &ProjectSymbol,
    call: &CallReference,
) -> Result<Vec<usize>, &'static str> {
    let mut found = Vec::new();
    for index in search.interfaces(method)? {
        let target = &search.names.visible.symbols[index];
        if !search.names.visible.declaration_complete(target) {
            return Err("Trait method declaration evidence is missing, conditional or conflicting");
        }
        let interface = traits
            .implemented_trait(target, call)
            .ok_or("Trait implementation identity is unknown")?;
        if !traits.available(interface, source, call) {
            continue;
        }
        if !crate::receivers::receiver_known(target) {
            return Err("Trait receiver signature is unknown");
        }
        if crate::receivers::is_static(target) {
            found.push(index);
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codegraide_core::{AnalyzerRegistry, analyze_source_files};
    use std::collections::BTreeMap;

    #[test]
    fn earlier_uncertainty_cannot_be_bypassed_by_a_later_nominal_target() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(
            directory.path().join("Cargo.toml"),
            "[package]\nname='sample'\nversion='0.1.0'\nedition='2024'\n",
        )
        .unwrap();
        let mut registry = AnalyzerRegistry::new();
        registry
            .register(Box::new(crate::RustAnalyzer::new().unwrap()))
            .unwrap();
        let mut analysis = analyze_source_files(
            BTreeMap::from([(
                "src/lib.rs".into(),
                br#"
struct Value;
trait Build { fn make() -> Self; }
impl Build for Value { fn make() -> Self { Self } }
#[cfg(any())] struct Uncertain;
#[cfg(any())] struct Duplicate;
#[cfg(not(any()))] struct Duplicate;
fn not_type() {}
fn run() { let _ = Value::make(); }
"#
                .to_vec(),
            )]),
            &mut registry,
        );
        analysis.selection.root = directory.path().into();
        let dependencies = crate::resolve_rust_dependencies(&analysis).unwrap();
        let resolved = crate::resolve_rust_calls(&analysis, &dependencies);
        let mut by_name = BTreeMap::new();
        for (index, symbol) in resolved.symbols.iter().enumerate() {
            by_name
                .entry(symbol.id.qualified_name.clone())
                .or_insert_with(Vec::new)
                .push(index);
        }
        let catalog = dependencies
            .local_units
            .iter()
            .map(|unit| (unit.id.qualified_name().to_owned(), unit.clone()))
            .collect();
        let visible = crate::scopes::VisibleSymbols::new(
            &resolved.symbols,
            &by_name,
            crate::project::files(&analysis),
            &catalog,
        );
        let mut bindings = crate::imports::ImportIndex::new(&dependencies);
        bindings.add_type_aliases(&analysis, &dependencies);
        bindings.add_exports(&analysis, &dependencies);
        let prelude = crate::prelude::PreludeIndex::new(&analysis, &dependencies);
        let local_imports = crate::local_imports::LocalImports::new(
            crate::project::files(&analysis),
            &dependencies,
        );
        let traits = TraitVisibility {
            visible: &visible,
            bindings: &bindings,
            prelude: &prelude,
            local_imports: &local_imports,
        };
        let source = resolved
            .symbols
            .iter()
            .find(|s| s.id.qualified_name == "sample::run")
            .unwrap();
        let call = crate::project::files(&analysis)
            .flat_map(|f| &f.facts.calls)
            .find(|c| c.callee == "Value::make")
            .unwrap();
        for variant in [
            "absent",
            "empty",
            "incomplete",
            "unchecked",
            "competing",
            "uncertain-declaration",
            "ambiguous-type",
            "non-type",
        ] {
            let good = ExpandedPaths {
                targets: ["sample::Value::make".into()].into_iter().collect(),
                ..Default::default()
            };
            let mut first = ExpandedPaths {
                targets: ["sample::Missing::make".into()].into_iter().collect(),
                ..Default::default()
            };
            match variant {
                "empty" => first.targets.clear(),
                "uncertain-declaration" => {
                    first.targets = ["sample::Uncertain::make".into()].into_iter().collect()
                }
                "ambiguous-type" => {
                    first.targets = ["sample::Duplicate::make".into()].into_iter().collect()
                }
                "non-type" => {
                    first.targets = ["sample::not_type::make".into()].into_iter().collect()
                }
                "incomplete" => first.incomplete = true,
                "unchecked" => first.unchecked = true,
                "competing" => {
                    first.targets.insert("sample::Value::make".into());
                }
                _ => {}
            }
            let result = candidates(call, source, &[first, good], &traits);
            if matches!(variant, "absent" | "empty") {
                assert!(matches!(result, Some(Ok(ref found)) if found.len() == 1));
            } else {
                assert!(matches!(result, Some(Err(_))), "{variant}: {result:?}");
            }
        }
    }
}
