//! Composition and execution contract for project dependency resolvers.
use crate::dependencies::{
    DependencyResolverDescriptor, DependencyResolverError, ResolvedProjectDependencies,
};
use crate::repository_model::RepositoryAnalysis;
use crate::source_model::LanguageId;
use std::collections::BTreeMap;
use std::fmt;
pub trait DependencyResolver {
    fn descriptor(&self) -> &DependencyResolverDescriptor;

    /// Pure language-owned label formatting; unknown conventions preserve identity.
    fn display_label(&self, name: &str) -> String {
        name.to_owned()
    }

    fn resolve(
        &self,
        analysis: &RepositoryAnalysis,
    ) -> Result<ResolvedProjectDependencies, DependencyResolverError>;
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DependencyResolverRegistryError {
    DuplicateLanguage(LanguageId),
    UnavailableLanguage(LanguageId),
}

impl fmt::Display for DependencyResolverRegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateLanguage(language) => write!(
                formatter,
                "dependency resolver for language {:?} is already registered",
                language.as_str()
            ),
            Self::UnavailableLanguage(language) => write!(
                formatter,
                "dependency resolver for language {:?} is not installed",
                language.as_str()
            ),
        }
    }
}

impl std::error::Error for DependencyResolverRegistryError {}

#[derive(Default)]
pub struct DependencyResolverRegistry {
    resolvers: BTreeMap<LanguageId, Box<dyn DependencyResolver>>,
}

impl DependencyResolverRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        resolver: Box<dyn DependencyResolver>,
    ) -> Result<(), DependencyResolverRegistryError> {
        let language = resolver.descriptor().language.clone();
        if self.resolvers.contains_key(&language) {
            return Err(DependencyResolverRegistryError::DuplicateLanguage(language));
        }
        self.resolvers.insert(language, resolver);
        Ok(())
    }

    pub fn languages(&self) -> impl Iterator<Item = &LanguageId> {
        self.resolvers.keys()
    }

    pub fn get(&self, language: &LanguageId) -> Option<&dyn DependencyResolver> {
        self.resolvers.get(language).map(Box::as_ref)
    }

    pub fn resolve(
        &self,
        language: &LanguageId,
        analysis: &RepositoryAnalysis,
    ) -> Result<ResolvedProjectDependencies, DependencyResolverError> {
        let resolver = self.get(language).ok_or_else(|| {
            DependencyResolverError::new(
                DependencyResolverRegistryError::UnavailableLanguage(language.clone()).to_string(),
            )
        })?;
        resolver.resolve(analysis)
    }
}
