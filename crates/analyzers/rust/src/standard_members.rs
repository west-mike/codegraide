//! Checked external identity and supported standard signatures, without local declarations.
use crate::imports::ExpandedPaths;
use crate::nominal::StandardType;
use crate::receivers::Receiver;

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct StandardMember<'a> {
    pub nominal: StandardType,
    pub name: &'a str,
}

impl<'a> StandardMember<'a> {
    /// Match the first standard boundary selected by ordinary lookup. Later
    /// fallback paths did not establish the selected identity and cannot replace it.
    pub fn identify(paths: &'a [ExpandedPaths]) -> Option<Self> {
        let selected = paths.iter().find(|path| {
            !path.targets.is_empty()
                && path.targets.iter().all(|target| {
                    matches!(target.split("::").next(), Some("std" | "core" | "alloc"))
                })
        })?;
        if selected.incomplete || selected.unchecked || selected.targets.len() != 1 {
            return None;
        }
        let path = selected.targets.iter().next()?;
        let parts: Vec<_> = path
            .split("::")
            .map(|part| part.strip_prefix("r#").unwrap_or(part))
            .collect();
        match parts.as_slice() {
            ["std" | "alloc", "string", "String", name] => Some(Self {
                nominal: StandardType::String,
                name,
            }),
            _ => None,
        }
    }

    /// Known identity does not imply a known method signature. Unknown signatures
    /// cannot establish receiver precedence or create a local definition.
    pub fn dereferenced_inherent(&self) -> bool {
        matches!((self.nominal, self.name), (StandardType::String, "trim"))
    }

    /// These catalogued members have a known standard boundary. Local trait
    /// competition must be checked separately before accepting that boundary.
    pub fn supports_boundary(&self) -> bool {
        matches!(
            (self.nominal, self.name),
            (StandardType::String, "trim" | "clone" | "push" | "push_str")
        )
    }

    pub fn inherent_receiver(&self) -> Option<Receiver> {
        match (self.nominal, self.name) {
            (StandardType::String, "push" | "push_str") => Some(Receiver::Mutable),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> ExpandedPaths {
        ExpandedPaths {
            targets: names.iter().map(|name| (*name).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn identity_is_independent_of_supported_method_signatures() {
        for prefix in [
            "std::string::String",
            "alloc::string::String",
            "std::string::r#String",
        ] {
            for name in ["push", "r#push_str", "trim", "unknown"] {
                let path = format!("{prefix}::{name}");
                let input = [paths(&[&path])];
                let member = StandardMember::identify(&input).unwrap();
                assert_eq!(member.nominal, StandardType::String);
                assert_eq!(member.name, name.strip_prefix("r#").unwrap_or(name));
                assert_eq!(
                    member.inherent_receiver().is_some(),
                    matches!(name, "push" | "r#push_str")
                );
            }
        }
    }

    #[test]
    fn selected_identity_cannot_be_replaced_by_later_fallbacks() {
        let mut unknown = paths(&["String::push"]);
        unknown.unchecked = true;
        let input = [paths(&["alloc::string::String::push"]), unknown];
        assert!(StandardMember::identify(&input).is_some());
        let input = [
            paths(&["std::vec::Vec::push"]),
            paths(&["alloc::string::String::push"]),
        ];
        assert!(StandardMember::identify(&input).is_none());
    }

    #[test]
    fn incomplete_or_competing_boundaries_do_not_prove_identity() {
        for (incomplete, unchecked) in [(true, false), (false, true)] {
            let mut input = paths(&["alloc::string::String::push"]);
            input.incomplete = incomplete;
            input.unchecked = unchecked;
            assert!(StandardMember::identify(&[input]).is_none());
        }
        assert!(
            StandardMember::identify(&[paths(&[
                "std::string::String::push",
                "alloc::string::String::push"
            ])])
            .is_none()
        );
        assert!(StandardMember::identify(&[paths(&["project::String::push"])]).is_none());
        assert!(
            StandardMember::identify(&[paths(&["std::string::String::pus r#h"])])
                .unwrap()
                .inherent_receiver()
                .is_none()
        );
    }
}
