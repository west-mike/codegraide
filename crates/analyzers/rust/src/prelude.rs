//! Conservative boundaries for edition-independent prelude constructors.
use crate::modules::{enclosing_module, file_roots};
use crate::paths::qualify;
use crate::project::files;
use crate::scopes::{contains, enclosing_region};
use codegraide_core::{
    CallForm, CallReference, Decorator, FileAnalysis, ImportScope, RepositoryAnalysis,
    ResolvedProjectDependencies, SymbolKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct PreludeIndex {
    disabled: BTreeSet<String>,
    core_only: BTreeSet<String>,
    possible_macro_imports: BTreeSet<String>,
}

impl PreludeIndex {
    pub fn new(analysis: &RepositoryAnalysis, dependencies: &ResolvedProjectDependencies) -> Self {
        let catalog = dependencies
            .local_units
            .iter()
            .map(|m| (m.id.qualified_name().to_owned(), m.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut index = Self::default();
        for file in files(analysis) {
            for root in file_roots(&catalog, &file.path) {
                index.attributes(&root, &file.facts.file_attributes);
                // An extern crate can import attributes crate-wide via macro_use.
                // Its import span covers the entire declaration, unlike a use leaf.
                if !root.contains("::")
                    && file
                        .facts
                        .dependencies
                        .iter()
                        .filter_map(|dependency| dependency.as_import())
                        .any(|import| {
                            file.facts
                                .declaration_visibility
                                .iter()
                                .any(|d| d.span == import.span)
                        })
                {
                    index.possible_macro_imports.insert(root.clone());
                }
                for symbol in &file.facts.symbols {
                    if symbol.kind == SymbolKind::Module {
                        index.attributes(
                            &qualify(&root, &symbol.qualified_name),
                            &symbol.decorators,
                        );
                    }
                }
            }
        }
        index
    }

    fn attributes(&mut self, scope: &str, attributes: &[Decorator]) {
        for attribute in attributes {
            let text = attribute.expression.split_whitespace().collect::<String>();
            if matches!(
                text.as_str(),
                "#![no_implicit_prelude]" | "#[no_implicit_prelude]" | "#![no_core]"
            ) || (text.contains("cfg_attr(")
                && ["no_std", "no_core", "no_implicit_prelude"]
                    .iter()
                    .any(|name| text.contains(name)))
            {
                self.disabled.insert(scope.to_owned());
            }
            if !scope.contains("::") && text == "#![no_std]" {
                self.core_only.insert(scope.to_owned());
            }
        }
    }

    pub fn builtin_tests_available(&self, context: &str) -> bool {
        self.implicit_names_enabled(context)
            && !self
                .possible_macro_imports
                .contains(context.split("::").next().unwrap_or_default())
    }

    pub fn implicit_names_enabled(&self, context: &str) -> bool {
        !context.starts_with("unlinked@")
            && !self
                .disabled
                .iter()
                .any(|scope| context == scope || context.starts_with(&format!("{scope}::")))
    }

    /// Only core and (without no_std) std are automatic extern-prelude roots.
    pub fn standard_namespace_available(&self, context: &str, path: &str) -> bool {
        match path.trim_start_matches("::").split("::").next() {
            Some("core") => true,
            Some("std") => !self
                .core_only
                .contains(context.split("::").next().unwrap_or_default()),
            _ => false,
        }
    }

    pub fn type_path(&self, context: &str, path: &str) -> Option<String> {
        if !self.implicit_names_enabled(context)
            || self.core_only.contains(context.split("::").next()?)
        {
            return None;
        }
        let (head, tail) = path.split_once("::").unwrap_or((path, ""));
        let nominal = match head {
            "String" => "alloc::string::String",
            "Vec" => "alloc::vec::Vec",
            _ => return None,
        };
        Some(if tail.is_empty() {
            nominal.to_owned()
        } else {
            qualify(nominal, tail)
        })
    }

    pub fn boundary(&self, context: &str, call: &CallReference) -> Option<String> {
        if !matches!(call.form, CallForm::Free | CallForm::Qualified)
            || !self.implicit_names_enabled(context)
        {
            return None;
        }
        let core_only = self.core_only.contains(context.split("::").next()?);
        let target = match call.callee.as_str() {
            "Some" | "Option::Some" => "core::option::Option::Some",
            "Ok" | "Result::Ok" => "core::result::Result::Ok",
            "Err" | "Result::Err" => "core::result::Result::Err",
            "Vec::new" if !core_only => "alloc::vec::Vec::new",
            "Vec::with_capacity" if !core_only => "alloc::vec::Vec::with_capacity",
            "String::new" if !core_only => "alloc::string::String::new",
            "String::with_capacity" if !core_only => "alloc::string::String::with_capacity",
            "Box::new" if !core_only => "alloc::boxed::Box::new",
            _ => return None,
        };
        Some(target.into())
    }
}

pub(crate) fn import_may_shadow(file: &FileAnalysis, call: &CallReference, head: &str) -> bool {
    let module = enclosing_module(file, call.enclosing_symbol.as_ref());
    file.facts
        .dependencies
        .iter()
        .filter_map(|r| r.as_import())
        .any(|import| {
            if !import.wildcard
                && import
                    .alias
                    .as_deref()
                    .or_else(|| import.module.as_deref().and_then(|m| m.rsplit("::").next()))
                    != Some(head)
            {
                return false;
            }
            if import.context.scope != ImportScope::Callable {
                return enclosing_module(file, import.enclosing_symbol.as_ref()) == module;
            }
            if let Some(region) = enclosing_region(file, import.span) {
                return contains(region, call.span);
            }
            import
                .enclosing_symbol
                .as_ref()
                .and_then(|id| file.facts.symbols.iter().find(|s| &s.id == id))
                .is_none_or(|owner| {
                    owner.span.start_byte <= call.span.start_byte
                        && owner.span.end_byte >= call.span.end_byte
                })
        })
}
