//! Nominal identity is independent of whether a local declaration exists.
use codegraide_core::ProjectSymbol;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum StandardType {
    String,
}

impl StandardType {
    pub fn paths(self) -> &'static [&'static str] {
        match self {
            Self::String => &["alloc::string::String", "std::string::String"],
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Nominal<'a> {
    Local(&'a ProjectSymbol),
    Standard(StandardType),
}

impl<'a> Nominal<'a> {
    pub fn local(self) -> Option<&'a ProjectSymbol> {
        match self {
            Self::Local(symbol) => Some(symbol),
            Self::Standard(_) => None,
        }
    }
}
impl<'a> From<&'a ProjectSymbol> for Nominal<'a> {
    fn from(symbol: &'a ProjectSymbol) -> Self {
        Self::Local(symbol)
    }
}
